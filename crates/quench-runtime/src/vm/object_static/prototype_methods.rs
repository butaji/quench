//! Object static builtins: prototype methods.

use super::*;
use crate::api::DescriptorFields;

/// The legacy `__defineGetter__` or `__defineSetter__` descriptor installing `function`.
fn legacy_accessor_descriptor(native: Native, function: Value) -> DescriptorFields<Value> {
    let (getter, setter) = match native {
        Native::ObjectPrototypeDefineGetter => (Some(function), None),
        Native::ObjectPrototypeDefineSetter => (None, Some(function)),
        _ => unreachable!("legacy accessor definition kind"),
    };
    DescriptorFields::<Value> {
        value: None,
        writable: None,
        enumerable: Some(true),
        configurable: Some(true),
        get: getter,
        set: setter,
    }
}

impl Vm {
    pub(in crate::vm) fn intrinsic_builtin_prototype(&mut self, native: Native) -> Value {
        self.realm
            .intrinsics
            .builtin_prototypes
            .get(&(self.realm.globals, native))
            .copied()
            .unwrap_or_else(|| {
                if self.realm.intrinsics.builtin_prototypes.is_empty() {
                    return self.proto.object;
                }
                let constructor = self.native_value(native);
                let atom = self.prototype_atom();
                self.own_property(constructor, atom)
                    .unwrap_or(self.proto.object)
            })
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn object_prototype_define_accessor(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let receiver = self.heap.root(receiver);
        let key_input = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let accessor = self
            .heap
            .root(args.get(1).copied().unwrap_or(Value::UNDEFINED));
        let mut target_root = None;
        let outcome = (|| {
            let value = self.heap.root_value(receiver).unwrap();
            let target = self.box_object_or_type_error(p, value)?;
            let target = self.heap.root(target);
            target_root = Some(target);
            if !self.is_function(self.heap.root_value(accessor).unwrap()) {
                return Err(self.type_error(p, "accessor is not callable".into()));
            }
            let input = self.heap.root_value(key_input).unwrap();
            let key = self.to_property_key(p, input)?;
            let function = self.heap.root_value(accessor).unwrap();
            let descriptor = legacy_accessor_descriptor(native, function);
            let target = self.heap.root_value(target).unwrap();
            self.define_property_or_throw(p, target, key, descriptor)?;
            Ok(Value::UNDEFINED)
        })();
        for root in [Some(receiver), Some(key_input), Some(accessor), target_root]
            .into_iter()
            .flatten()
        {
            self.heap.release_root(root);
        }
        outcome
    }

    pub(in crate::vm) fn object_prototype_to_locale_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, this)?;
        if this.as_number().is_some() || matches!(self.heap.get(this), Some(Cell::BigInt(_))) {
            let text = self.to_string(p, this)?;
            return Ok(self.heap.alloc_string(text.into()));
        }
        if let Some((
            crate::BuiltinBrand::NumberObject | crate::BuiltinBrand::BigIntObject,
            value,
        )) = self.boxed_primitive_data(this)
        {
            let text = self.to_string(p, value)?;
            return Ok(self.heap.alloc_string(text.into()));
        }
        let to_string = self.intern_atom("toString");
        let method = self.get_property(p, this, to_string)?;
        if !self.is_function(method) {
            return Err(self.type_error(p, "toString is not callable".into()));
        }
        self.call_value(p, method, this, &[])
    }

    pub fn object_prototype_to_string(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        let proxy_array =
            matches!(self.heap.get(value), Some(Cell::Proxy { .. })) && self.is_array(p, value)?;
        let boxed_brand = self.boxed_primitive_data(value).and_then(|(brand, _)| {
            use crate::BuiltinBrand as B;
            match brand {
                B::StringObject => Some("String"),
                B::BooleanObject => Some("Boolean"),
                B::NumberObject => Some("Number"),
                _ => None,
            }
        });
        let brand = self.object_prototype_brand(value, proxy_array, boxed_brand);
        let tag = if value.is_null() || value.is_undefined() {
            None
        } else {
            self.well_known_symbols
                .get(WellKnownSymbol::ToStringTag)
                .map(|symbol| self.get_index(p, value, symbol))
                .transpose()?
        };
        let tag = tag.and_then(|tag| self.heap.string(tag).map(|text| text.to_string()));
        Ok(self.builtin_brand_string(tag.as_deref().unwrap_or(brand)))
    }

    /// The builtinTag of `value` for `Object.prototype.toString`: its primitive kind, else its
    /// boxed brand, its array or function kind, else its cell kind.
    fn object_prototype_brand(
        &self,
        value: Value,
        proxy_array: bool,
        boxed_brand: Option<&'static str>,
    ) -> &'static str {
        if let Some(brand) = self.object_prototype_primitive_brand(value) {
            brand
        } else if let Some(brand) = boxed_brand {
            brand
        } else if let Some(object) = self.heap.array(value) {
            if object.is_arguments_object() {
                "Arguments"
            } else {
                "Array"
            }
        } else if self.heap.is_function_value(value) {
            "Function"
        } else {
            self.object_prototype_cell_tag(value, proxy_array)
        }
    }

    /// The builtinTag of an undefined, null, boolean, number or error value.
    fn object_prototype_primitive_brand(&self, value: Value) -> Option<&'static str> {
        if value.is_undefined() || value.is_deleted() {
            Some("Undefined")
        } else if value.is_null() {
            Some("Null")
        } else if value.as_bool().is_some() {
            Some("Boolean")
        } else if value.as_number().is_some() {
            Some("Number")
        } else if self.error_is_error(value) {
            Some("Error")
        } else {
            None
        }
    }

    /// The builtinTag of an object cell, which the cell kind alone decides.
    fn object_prototype_cell_tag(&self, value: Value, proxy_array: bool) -> &'static str {
        // Object.prototype.toString's builtinTag, a separate concept from `Cell::class_name`
        // (BigInt and Symbol read as Object here). The spec's builtinTag names only Date,
        // RegExp and Error among these cells; the buffer, view and weak rows are extra.
        match self.heap.get(value) {
            Some(Cell::Proxy { .. }) if proxy_array => "Array",
            Some(Cell::Proxy { .. }) if self.is_function(value) => "Function",
            _ if self.heap.is_string(value) => "String",
            Some(Cell::BigInt(_)) => "Object",
            _ if self.heap.is_symbol(value) => "Object",
            _ => self.object_prototype_object_tag(value),
        }
    }

    /// The builtinTag of the object cells `object_prototype_cell_tag` leaves to their kind.
    fn object_prototype_object_tag(&self, value: Value) -> &'static str {
        match self.heap.get(value) {
            Some(Cell::Date { .. }) => "Date",
            Some(Cell::RegExp { .. }) => "RegExp",
            Some(Cell::ArrayBuffer { .. }) => "ArrayBuffer",
            Some(Cell::DataView { .. }) => "DataView",
            Some(Cell::TypedArray { object, .. }) => object.native.kind().name(),
            Some(Cell::WeakRef { .. }) => "WeakRef",
            Some(Cell::FinalizationRegistry { .. }) => "FinalizationRegistry",
            Some(Cell::Error(_)) => "Error",
            _ => "Object",
        }
    }

    pub(in crate::vm) fn install_object_prototype_methods(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        self.install_rows_in_realm(program, prototype, Holder::ObjectPrototype, realm)?;
        let prototype_atom = self.intern_atom("__proto__");
        let getter = self.realm_native_value_optional(Native::ObjectPrototypeProtoGetter, realm);
        let setter = self.realm_native_value_optional(Native::ObjectPrototypeProtoSetter, realm);
        self.set_builtin_function_name(getter, "get __proto__")?;
        self.set_builtin_function_name(setter, "set __proto__")?;
        self.set_property_with_attributes(
            prototype,
            prototype_atom,
            Value::UNDEFINED,
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(getter),
                setter: Some(setter),
            },
        )?;
        Ok(())
    }

    pub(in crate::vm) fn realm_native_value(
        &mut self,
        native: Native,
        realm: Value,
        current_realm: bool,
    ) -> Value {
        if current_realm {
            self.native_value(native)
        } else {
            self.native_with_realm(native, Value::NULL, realm)
        }
    }

    pub(super) fn realm_native_value_optional(
        &mut self,
        native: Native,
        realm: Option<Value>,
    ) -> Value {
        match realm {
            Some(realm) => self.native_with_realm(native, Value::NULL, realm),
            None => self.native_value(native),
        }
    }

    pub(in crate::vm) fn set_realm_builtin_named(
        &mut self,
        _program: &ResidualProgram,
        object: Value,
        name: &str,
        native: Native,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        let function = self.realm_native_value_optional(native, realm);
        self.set_builtin_function_name(function, name)?;
        self.set_builtin_value_named(object, name, function)
    }
}
