use super::property_key::PropertyKey;
use std::ops::ControlFlow;
use super::*;
use crate::heap::PrivateBrand;

mod species_diagnostics;
mod property_writes;
mod plain_access;
mod proof_chains;
mod private_members;
pub mod ordinary_chain;
mod function_reflection;
mod plain_key_set;
mod proxy_get;
mod proxy_set;

/// Where constructors of one shape hold their own `@@species` getter
/// (`Vm::has_intrinsic_species_getter`) under one `prototype_layout_epoch`: the shape names
/// the slot and that the slot holds the getter itself, and shape compaction advances the
/// epoch, so a proof never names a renumbered shape. The getter may change in place, so each use
/// reads the slot. It reads no prototype, so it keeps the global epoch, which only the events
/// every proof shares advance (a compaction, a collection reusing a prototype's record), rather
/// than a chain's cell.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct SpeciesSlotProof {
    shape: u32,
    slot: usize,
}

pub(super) enum DiagnosticProperty {
    Absent,
    Data(Value),
    Blocked,
}

impl Vm {

    pub fn get_symbol_property_with_receiver(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if self.is_host_private_symbol(key) {
            if matches!(self.heap.get(object), Some(Cell::Proxy { .. })) {
                return Ok(Value::UNDEFINED);
            }
            let Some((value, attributes)) = self.ordinary_own_property(p, object, key)? else {
                return Ok(Value::UNDEFINED);
            };
            return if attributes.accessor {
                match attributes.getter.filter(|value| !value.is_undefined()) {
                    Some(getter) => self.call_value(p, getter, receiver, &[]),
                    None => Ok(Value::UNDEFINED),
                }
            } else {
                Ok(value)
            };
        }
        if object == receiver
            && let Some(value) = self.plain_property_get(object, PropertyKey::symbol(key))
        {
            return Ok(value);
        }
        let mut owner = self.primitive_prototype(object).unwrap_or(object);
        loop {
            if let Some(Cell::Proxy {
                target, handler, ..
            }) = self.heap.get(owner)
            {
                let (target, handler) = (*target, *handler);
                return self.proxy_get(p, target, handler, receiver, PropertyKey::symbol(key));
            }
            if let Some(value) = self.symbol_property(owner, key) {
                let attributes = self
                    .property_attributes(owner, PropertyKey::symbol(key))
                    .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
                if attributes.accessor {
                    return attributes
                        .getter
                        .filter(|getter| !getter.is_undefined())
                        .map_or(Ok(Value::UNDEFINED), |getter| {
                            self.call_value(p, getter, receiver, &[])
                        });
                }
                return Ok(value);
            }
            let Some(data) = self.object_data(owner) else {
                return Ok(Value::UNDEFINED);
            };
            owner = data.proto();
            if owner.is_null() {
                return Ok(Value::UNDEFINED);
            }
        }
    }

    pub fn get_property(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
    ) -> Result<Value, JsError> {
        self.get_property_with_receiver(p, object, atom, object)
    }

    pub(super) fn get_property_with_receiver(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if let Some(value) = self.plain_named_load(object, atom) {
            return Ok(value);
        }
        let _stack = self.enter_stack()?;
        // Only plain named reads record proofs, so a proved getter needs no key checks.
        if let Some(getter) = self.proved_getter(object, PropertyKey::string(atom)) {
            return self.call_value(p, getter, receiver, &[]);
        }
        let private_name = self.is_private_name(atom);
        if object.is_null() || object.is_undefined() {
            let property = self.atom_name(atom).to_owned();
            return Err(self.nullish_property_error(p, object, Some(&property)));
        }
        if !private_name && let Some(read) = self.restricted_function_read(object, atom) {
            return read;
        }
        let private_target = object;
        let mut object = match self.primitive_read_holder(object, atom) {
            ControlFlow::Break(builtin) => return Ok(builtin),
            ControlFlow::Continue(holder) => holder,
        };
        if private_name {
            self.check_private_brand_for_read(p, private_target, atom)?;
            if let Some(value) = self.private_field_value(p, private_target, atom) {
                return Ok(value);
            }
        }
        loop {
            match self.ordinary_chain_step(p, object, atom, receiver, private_name) {
                ControlFlow::Break(read) => return read,
                ControlFlow::Continue(link) => object = link,
            }
            self.evaluate_deferred_namespace_for_key(
                p,
                object,
                Some(super::property_key::PropertyKey::string(atom)),
            )?;
            if let Some(Cell::Proxy {
                target, handler, ..
            }) = self.heap.get(object)
            {
                let (target, handler) = (*target, *handler);
                // Private names are not property keys observable through a
                // Proxy. Forwarding here would incorrectly let the target's
                // hidden storage satisfy a private access on the Proxy.
                if private_name {
                    return Err(
                        self.type_error(p, "private member is not present on this object".into())
                    );
                }
                return self.proxy_get(p, target, handler, receiver, PropertyKey::string(atom));
            }
            // The object's own shape slot is resolved once, for both its accessor flag and its value.
            let own_slot = self.own_shape_slot(object, atom);
            if let Some(attributes) = self.property_attributes_at(object, PropertyKey::string(atom), own_slot)
                && attributes.accessor
            {
                if private_name && attributes.getter.is_none() {
                    return Err(
                        self.type_error(p, "private accessor does not have a getter".into())
                    );
                }
                return match attributes.getter {
                    Some(getter) => self.call_value(p, getter, receiver, &[]),
                    None => Ok(Value::UNDEFINED),
                };
            }
            if self
                .object_data(object)
                .is_some_and(Object::is_module_namespace)
            {
                return Ok(self
                    .module_namespace_value(p, object, atom)?
                    .unwrap_or(Value::UNDEFINED));
            }
            if self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
                && let Some(index) = super::object_static::array_index(self.atom_name(atom))
                && let Some(elements) = self.heap.array_elements(object)
            {
                let value = elements
                    .get(index as usize)
                    
                    .filter(|value| !value.is_deleted())
                    .or_else(|| self.heap.sparse_get(object, index as usize));
                if let Some(value) = value.filter(|value| !value.is_deleted()) {
                    return Ok(value);
                }
            }
            if matches!(self.heap.get(object), Some(Cell::TypedArray { .. })) {
                match Self::typed_array_index_key(self.atom_name(atom)) {
                    super::object_descriptors::TypedArrayIndexKey::Index(index) => {
                        return Ok(self
                            .typed_array_get(object, index)
                            .unwrap_or(Value::UNDEFINED));
                    }
                    super::object_descriptors::TypedArrayIndexKey::Invalid => {
                        return Ok(Value::UNDEFINED);
                    }
                    super::object_descriptors::TypedArrayIndexKey::NotCanonical => {}
                }
            }
            if let Some(v) = self.own_property_at(object, atom, own_slot).or_else(|| self.string_wrapper_unit(object, PropertyKey::string(atom))) {
                return Ok(v);
            }
            if let Some(data) = self.heap.object_record(object) {
                object = data.proto();
            } else if object.direct_array_index().is_some() {
                object = self
                    .heap
                    .object(object)
                    .expect("live direct array retains its object header")
                    .proto();
            } else if let Some(symbol) = self.heap.symbol_data(object) {
                let description = symbol.clone();
                match self.atom_name(atom) {
                    "description" => {
                        return Ok(description
                            .as_ref()
                            .map(|value| {
                                self.heap.alloc_string(value.as_ref().into())
                            })
                            .unwrap_or(Value::UNDEFINED));
                    }
                    "toString" => return Ok(self.native_value(Native::SymbolToString)),
                    "valueOf" => return Ok(self.native_value(Native::SymbolValueOf)),
                    _ => {
                        object = self
                            .primitive_prototype(object)
                            .unwrap_or(self.object_proto)
                    }
                }
            } else {
                match self.heap.get(object) {
                    Some(Cell::ArrayBuffer { object: x, .. }) => object = x.proto(),
                    Some(Cell::TypedArray { object: x, .. }) => object = x.proto(),
                    Some(Cell::DataView { object: x, .. }) => object = x.proto(),
                    _ if let Some(v) = self.heap.string(object)  => {
                        let length = v.len();
                        if self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
                            && let Some(index) = super::object_static::array_index(self.atom_name(atom))
                            && let Some(unit) = self.string_index_value(object, index as usize)
                        {
                            return Ok(unit);
                        }
                        if atom == self.length_atom {
                            return Ok(Value::number(length as f64));
                        }
                        let prototype = self
                            .primitive_prototype(object)
                            .unwrap_or(self.string_proto);
                        return self.get_property_with_receiver(p, prototype, atom, object);
                    }
                    Some(Cell::BigInt(_)) => {
                        object = self
                            .primitive_prototype(object)
                            .unwrap_or(self.object_proto)
                    }
                    Some(Cell::Date { object: x, .. })
                    | Some(Cell::TemporalDuration { object: x, .. })
                    | Some(Cell::TemporalPlainDate { object: x, .. })
                    | Some(Cell::TemporalPlainDateTime { object: x, .. })
                    | Some(Cell::TemporalPlainMonthDay { object: x, .. })
                    | Some(Cell::TemporalPlainYearMonth { object: x, .. })
                    | Some(Cell::TemporalZonedDateTime { object: x, .. })
                    | Some(Cell::TemporalInstant { object: x, .. }) => object = x.proto(),
                    Some(Cell::ShadowRealm { object: x, .. }) => object = x.proto(),
                    Some(Cell::RegExp { object: x, .. }) => object = x.proto(),
                    Some(Cell::WeakMap { object: x, .. })
                    | Some(Cell::WeakSet { object: x, .. }) => object = x.proto(),
                    Some(Cell::WeakRef { object: x, .. }) => object = x.proto(),
                    Some(Cell::FinalizationRegistry { object: x, .. }) => object = x.proto(),
                    _ => match self.heap.object(object) {
                        Some(x) => object = x.proto(),
                        None => return Ok(Value::UNDEFINED),
                    },
                }
            }
            if object.is_null() {
                return if private_name {
                    let home = self.private_brand_home(p, private_target, atom);
                    if let Some(home) = home {
                        if let Some(attributes) = self.property_accessor(home, atom) {
                            if let Some(getter) = attributes.getter {
                                return self.call_value(p, getter, receiver, &[]);
                            }
                            return Err(self
                                .type_error(p, "private accessor does not have a getter".into()));
                        }
                        if let Some(value) = self.own_property(home, atom) {
                            return Ok(value);
                        }
                    }
                    Err(self.type_error(p, "private member is not present on this object".into()))
                } else {
                    Ok(Value::UNDEFINED)
                };
            }
        }
    }

}

/// What a proving walk (`Vm::prove_load`) found.
pub(in crate::vm) enum ProvedLoad {
    /// The key's data value.
    Value(Value),
    /// No link holds the key.
    Absent,
    /// The key is an accessor, with its getter if it has one.
    Getter(Option<Value>),
    /// A link no proof covers: exotic, dictionary or descriptor-held.
    Unproved,
}
