//! Side-effect-free diagnostics for rejected ordinary property assignments.
use super::property_key::PropertyKey;
use super::*;
use crate::vm::private_slots::refusals::PrivateAccess;

impl Vm {
    pub(super) fn diagnostic_object_receiver(&mut self, object: Value) -> String {
        let to_string = self.atom.runtime.to_string;
        let method = self.diagnostic_data_property(object, PropertyKey::string(to_string));
        if method.is_some_and(|method| {
            matches!(
                self.heap.function(method),
                Some(FunctionRecord {
                    kind: FunctionKind::Native(Native::ObjectPrototypeToString),
                    ..
                })
            )
        }) {
            let name = self.receiver_constructor_name(object);
            return format!(
                "#<{}>",
                name.as_ref().map_or("Object", |name| name.host_string())
            );
        }
        let tag = self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .and_then(|symbol| self.diagnostic_data_property(object, PropertyKey::symbol(symbol)))
            .and_then(|value| {
                self.heap
                    .string(value)
                    .map(|text| text.host_string().to_owned())
            });
        format!(
            "[object {}]",
            tag.as_deref()
                .unwrap_or_else(|| self.builtin_class_tag(object))
        )
    }
    pub(super) fn nullish_assignment_error(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: &str,
    ) -> JsError {
        let kind = if object.is_null() {
            "null"
        } else {
            "undefined"
        };
        self.type_error(
            p,
            format!("Cannot set properties of {kind} (setting '{key}')"),
        )
    }

    pub(super) fn primitive_assignment_error(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
    ) -> JsError {
        let key = self.atom_name(atom).to_owned();
        let kind = self.primitive_kind(object);
        let value = self.detail_string(object);
        if self.string_index_read_only(object, &key) {
            return self.type_error(
                p,
                format!("Cannot assign to read only property '{key}' of string '{value}'"),
            );
        }
        if let Some(error) = self.primitive_chain_refusal(p, object, atom, &key, kind, &value) {
            return error;
        }
        self.type_error(
            p,
            format!("Cannot create property '{key}' on {kind} '{value}'"),
        )
    }

    /// The type name of a primitive `object` in an assignment diagnostic.
    fn primitive_kind(&self, object: Value) -> &'static str {
        if object.as_bool().is_some() {
            "boolean"
        } else if object.as_number().is_some() {
            "number"
        } else {
            match self.heap.get(object) {
                _ if self.heap.is_string(object) => "string",
                _ if self.heap.is_symbol(object) => "symbol",
                Some(Cell::BigInt(_)) => "bigint",
                _ => "value",
            }
        }
    }

    /// The class name of a primitive `kind` in the getter-only diagnostic.
    fn primitive_class_name(kind: &str) -> &'static str {
        match kind {
            "boolean" => "Boolean",
            "number" => "Number",
            "string" => "String",
            "symbol" => "Symbol",
            "bigint" => "BigInt",
            _ => "Object",
        }
    }

    /// Whether `key` names a read-only own property of the string `object`: its `length`, or an
    /// index within the string.
    fn string_index_read_only(&self, object: Value, key: &str) -> bool {
        match self.heap.get(object) {
            _ if let Some(text) = self.heap.string(object) => {
                key == "length"
                    || super::object_static::array_index(key)
                        .is_some_and(|index| (index as usize) < text.len())
            }
            _ => false,
        }
    }

    /// The refusal a primitive's prototype chain gives the assignment of `atom`: a getter-only
    /// accessor, or a read-only data property, before a Proxy or the chain's end. `None` where the
    /// chain does not refuse it.
    fn primitive_chain_refusal(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        key: &str,
        kind: &str,
        value: &str,
    ) -> Option<JsError> {
        let mut prototype = self.primitive_prototype(object);
        while let Some(holder) = prototype {
            if self.proxy_parts(holder).is_some() {
                break;
            }
            if let Some(attributes) = self.property_attributes(holder, PropertyKey::string(atom)) {
                return self.primitive_attribute_refusal(p, attributes, key, kind, value);
            }
            prototype = self
                .object_data(holder)
                .map(|data| data.proto())
                .filter(|value| !value.is_null());
        }
        None
    }

    /// The refusal of assigning over the prototype property `attributes` of a primitive: a
    /// getter-only accessor, or a read-only data property. `None` where the property accepts it.
    fn primitive_attribute_refusal(
        &mut self,
        p: &ResidualProgram,
        attributes: PropertyAttributes,
        key: &str,
        kind: &str,
        value: &str,
    ) -> Option<JsError> {
        if attributes.accessor && attributes.setter.is_none() {
            let class = Self::primitive_class_name(kind);
            return Some(self.type_error(
                p,
                format!("Cannot set property {key} of [object {class}] which has only a getter"),
            ));
        }
        if !attributes.accessor && !attributes.writable {
            return Some(self.type_error(
                p,
                format!("Cannot assign to read only property '{key}' of {kind} '{value}'"),
            ));
        }
        None
    }

    pub(super) fn rejected_assignment_error(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        define: bool,
    ) -> JsError {
        if self.is_private_name(atom) {
            return self.private_access_error(p, object, atom, PrivateAccess::Write);
        }
        let key = self.atom_name(atom).to_owned();
        if let Some(error) = self.rejected_holder_refusal(p, object, atom, &key) {
            return error;
        }
        if self
            .object_data(object)
            .is_some_and(|data| !data.is_extensible(self.heap.extras_arena()))
        {
            let verb = if define { "define" } else { "add" };
            return self.type_error(
                p,
                format!("Cannot {verb} property {key}, object is not extensible"),
            );
        }
        self.type_error(p, "cannot assign property".into())
    }

    /// The refusal that an own `attributes` of a holder gives the assignment of `key` to `object`:
    /// a getter-only accessor, or a read-only data property.
    fn attribute_refusal(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: &str,
        attributes: PropertyAttributes,
    ) -> Option<JsError> {
        let receiver = if self.heap.object_record(object).is_some() {
            self.diagnostic_object_receiver(object)
        } else {
            self.detail_string(object)
        };
        if attributes.accessor && attributes.setter.is_none() {
            return Some(self.type_error(
                p,
                format!("Cannot set property {key} of {receiver} which has only a getter"),
            ));
        }
        if !attributes.accessor && !attributes.writable {
            return Some(self.type_error(
                p,
                format!("Cannot assign to read only property '{key}' of object '{receiver}'"),
            ));
        }
        None
    }

    /// The refusal the holders of `object`'s chain give the assignment of `key`: a getter-only
    /// accessor or a read-only data property, found before a Proxy or the chain's end. `None` where
    /// no holder refuses it.
    fn rejected_holder_refusal(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        key: &str,
    ) -> Option<JsError> {
        let mut holder = object;
        loop {
            // Diagnostics must not re-enter user accessors or Proxy traps.
            if self.proxy_parts(holder).is_some() {
                break;
            }
            if let Some(attributes) = self.property_attributes(holder, PropertyKey::string(atom)) {
                if let Some(error) = self.attribute_refusal(p, object, key, attributes) {
                    return Some(error);
                }
                break;
            }
            let Some(data) = self.object_data(holder) else {
                break;
            };
            holder = data.proto();
            if holder.is_null() {
                break;
            }
        }
        None
    }
}
