
use super::property_key::PropertyKey;
use super::*;
use crate::heap::PrivateBrand;
use crate::vm::private_slots::refusals::PrivateAccess;
use std::ops::ControlFlow;
use quench_edge::ShapeId;

mod chain_steps;
mod function_reflection;
pub mod ordinary_chain;
mod plain_access;
mod plain_key_set;
mod private_members;
mod proof_chains;
mod property_writes;
mod proxy_get;
mod proxy_set;
mod species_diagnostics;

/// Where constructors of one shape hold their own `@@species` getter
/// (`Vm::has_intrinsic_species_getter`) under one `prototype_layout_epoch`: the shape names
/// the slot and that the slot holds the getter itself, and shape compaction advances the
/// epoch, so a proof never names a renumbered shape. The getter may change in place, so each use
/// reads the slot. It reads no prototype, so it keeps the global epoch, which only the events
/// every proof shares advance (a compaction, a collection reusing a prototype's record), rather
/// than a chain's cell.
#[derive(PartialEq, Eq)]
pub(super) struct SpeciesSlotProof {
    shape: ShapeId,
    slot: quench_rows::SlotIndex,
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
            return self.host_private_symbol_read(p, object, key, receiver);
        }
        if object == receiver
            && let Some(value) = self.plain_property_get(object, PropertyKey::symbol(key))
        {
            return Ok(value);
        }
        let mut owner = self.primitive_prototype(object).unwrap_or(object);
        loop {
            if let Some(read) = self.symbol_owner_read(p, owner, key, receiver) {
                return read;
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

    /// The read of a host-private symbol `key` from `object`: a Proxy has none, and an own property
    /// answers it through its getter with `receiver` when it is an accessor.
    fn host_private_symbol_read(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if matches!(self.heap.get(object), Some(Cell::Proxy { .. })) {
            return Ok(Value::UNDEFINED);
        }
        let Some((value, attributes)) = self.ordinary_own_property(p, object, key)? else {
            return Ok(Value::UNDEFINED);
        };
        if attributes.accessor {
            match attributes.getter.filter(|value| !value.is_undefined()) {
                Some(getter) => self.call_value(p, getter, receiver, &[]),
                None => Ok(Value::UNDEFINED),
            }
        } else {
            Ok(value)
        }
    }

    /// The read of the symbol `key` from one link of the chain `get_symbol_property_with_receiver`
    /// walks: a Proxy forwards it, an own property answers it, and `None` passes it to the prototype.
    fn symbol_owner_read(
        &mut self,
        p: &ResidualProgram,
        owner: Value,
        key: Value,
        receiver: Value,
    ) -> Option<Result<Value, JsError>> {
        if let Some(Cell::Proxy {
            target, handler, ..
        }) = self.heap.get(owner)
        {
            let (target, handler) = (*target, *handler);
            return Some(self.proxy_get(p, target, handler, receiver, PropertyKey::symbol(key)));
        }
        let value = self.symbol_property(owner, key)?;
        let attributes = self
            .property_attributes(owner, PropertyKey::symbol(key))
            .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
        if attributes.accessor {
            return Some(
                attributes
                    .getter
                    .filter(|getter| !getter.is_undefined())
                    .map_or(Ok(Value::UNDEFINED), |getter| {
                        self.call_value(p, getter, receiver, &[])
                    }),
            );
        }
        Some(Ok(value))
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
            return Err(self.nullish_read_error(p, object, atom));
        }
        if !private_name && let Some(read) = self.restricted_function_read(object, atom) {
            return read;
        }
        if let Some(res) = self.try_typed_non_object_get(p, object, atom) {
            return res;
        }
        let private_target = object;
        let object = match self.primitive_read_holder(object, atom) {
            ControlFlow::Break(builtin) => return Ok(builtin),
            ControlFlow::Continue(holder) => holder,
        };
        self.get_property_after_holder(p, object, atom, receiver, private_name, private_target)
    }

    fn get_property_after_holder(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        receiver: Value,
        private_name: bool,
        private_target: Value,
    ) -> Result<Value, JsError> {
        if private_name
            && let Some(value) = self.read_private_field(p, private_target, atom)?
        {
            return Ok(value);
        }
        self.get_property_chain(p, object, atom, receiver, private_name, private_target)
    }

    fn read_private_field(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
    ) -> Result<Option<Value>, JsError> {
        self.check_private_brand(p, target, atom, PrivateAccess::Read)?;
        Ok(self.private_field_value(p, target, atom))
    }

    #[cold]
    #[inline(never)]
    fn try_typed_non_object_get(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
    ) -> Option<Result<Value, JsError>> {
        if p.key_rule != crate::bytecode::KeyRule::TypedValue || self.object_data(object).is_some()
        {
            return None;
        }
        if self.raw_meta_hook(object, super::MetaHook::Index).is_some() {
            let key = self.atom_string(atom);
            return Some(self.invoke_meta_index(p, object, key));
        }
        Some(Err(self.expected_error(p, Expected::AttemptToIndexANonObjectValue)))
    }

    /// The walk of `get_property_with_receiver` up the chain from `object`: each link answers the
    /// read from its own properties, or passes it to its prototype.
    fn get_property_chain(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        receiver: Value,
        private_name: bool,
        private_target: Value,
    ) -> Result<Value, JsError> {
        let mut object = object;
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
            if let Some(read) = self.proxy_chain_read(p, object, atom, receiver, private_name) {
                return read;
            }
            if let Some(read) = self.own_chain_read(p, object, atom, receiver, private_name) {
                return read;
            }
            if self.has_mutated_meta_index(object, private_target) {
                return self.absent_chain_read(p, private_name, private_target, atom, receiver);
            }
            match self.chain_step_holder(p, object, atom) {
                ControlFlow::Break(read) => return read,
                ControlFlow::Continue(next) => object = next,
            }
            if object.is_null() {
                return self.absent_chain_read(p, private_name, private_target, atom, receiver);
            }
        }
    }

    #[inline]
    fn has_mutated_meta_index(&self, object: Value, private_target: Value) -> bool {
        self.atom.meta_hooks.index_mutated
            && object == private_target
            && self.object_data(object).is_some_and(|data| self.has_metatable(data))
    }

    /// The read of a link that is a Proxy: forwarded to its target, which private names never reach.
    fn proxy_chain_read(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        receiver: Value,
        private_name: bool,
    ) -> Option<Result<Value, JsError>> {
        let Some(Cell::Proxy {
            target, handler, ..
        }) = self.heap.get(object)
        else {
            return None;
        };
        let (target, handler) = (*target, *handler);
        // Private names are not property keys observable through a
        // Proxy. Forwarding here would incorrectly let the target's
        // hidden storage satisfy a private access on the Proxy.
        if private_name {
            return Some(Err(self.private_access_error(
                p,
                object,
                atom,
                PrivateAccess::Read,
            )));
        }
        Some(self.proxy_get(p, target, handler, receiver, PropertyKey::string(atom)))
    }

    /// The read of `atom` from the own properties of a link that is not a Proxy: an accessor, a
    /// module namespace's binding, an array's element, a typed array's index, or an own data
    /// property. `None` where the link lacks the name and the read goes on to its prototype.
    fn own_chain_read(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        receiver: Value,
        private_name: bool,
    ) -> Option<Result<Value, JsError>> {
        // The object's own shape slot is resolved once, for both its accessor flag and its value.
        let own_slot = self.own_shape_slot(object, atom);
        if let Some(read) =
            self.own_accessor_read(p, object, atom, own_slot, receiver, private_name)
        {
            return Some(read);
        }
        if self
            .object_data(object)
            .is_some_and(|object| object.is_module_namespace(self.heap.extras_arena()))
        {
            return Some(
                self.module_namespace_value(p, object, atom)
                    .map(|value| value.unwrap_or(Value::UNDEFINED)),
            );
        }
        if let Some(value) = self.array_index_own_value(object, atom) {
            return Some(Ok(value));
        }
        if let Some(value) = self.typed_array_own_read(object, atom) {
            return Some(Ok(value));
        }
        self.own_data_or_string_value(object, atom, own_slot).map(Ok)
    }

    fn own_data_or_string_value(
        &mut self,
        object: Value,
        atom: Atom,
        own_slot: Option<quench_rows::SlotIndex>,
    ) -> Option<Value> {
        let hidden_retained_nil = self.proto_mutated_after_nil()
            && self.object_data(object).is_some_and(|data| self.has_metatable(data));
        self.own_property_at(object, atom, own_slot)
            .filter(|v| !(hidden_retained_nil && v.is_undefined()))
            .or_else(|| self.string_wrapper_unit(object, PropertyKey::string(atom)))
    }

    /// The read of an own accessor `atom` holds at `own_slot`, through its getter with `receiver`. A
    /// private accessor without a getter is an error. `None` where the own property is no accessor.
    fn own_accessor_read(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        own_slot: Option<quench_rows::SlotIndex>,
        receiver: Value,
        private_name: bool,
    ) -> Option<Result<Value, JsError>> {
        let attributes =
            self.property_attributes_at(object, PropertyKey::string(atom), own_slot)?;
        if !attributes.accessor {
            return None;
        }
        if private_name && attributes.getter.is_none() {
            return Some(Err(self.private_missing_getter_error(p, atom)));
        }
        Some(match attributes.getter {
            Some(getter) => self.call_value(p, getter, receiver, &[]),
            None => Ok(Value::UNDEFINED),
        })
    }

    /// The element of `object` that `atom` names, when `object` is an array and the element is
    /// present (in its elements or its sparse part).
    fn array_index_own_value(&self, object: Value, atom: Atom) -> Option<Value> {
        if self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            && let Some(index) = super::object_static::array_index(self.atom_name(atom))
            && !self.heap.array(object).is_some_and(|array| array.is_one_based(&self.heap.extras_arena, &self.heap.element_arena))
        {
            return self
                .heap
                .indexed_present_element(object, index as usize)
                .or_else(|| {
                    self.heap
                        .sparse_get(object, index as usize)
                        .filter(|value| !value.is_deleted())
                });
        }
        None
    }

    /// The read of a typed array's index `atom`: its element, or `undefined` for an index out of
    /// range. `None` where `atom` is not a canonical numeric key.
    fn typed_array_own_read(&mut self, object: Value, atom: Atom) -> Option<Value> {
        if !matches!(self.heap.get(object), Some(Cell::TypedArray { .. })) {
            return None;
        }
        match Self::typed_array_index_key(self.atom_name(atom)) {
            super::object_descriptors::TypedArrayIndexKey::Index(index) => Some(
                self.typed_array_get(object, index)
                    .unwrap_or(Value::UNDEFINED),
            ),
            super::object_descriptors::TypedArrayIndexKey::Invalid => Some(Value::UNDEFINED),
            super::object_descriptors::TypedArrayIndexKey::NotCanonical => None,
        }
    }

    /// The error of a named read from `undefined` or `null`, naming the property. Only a read
    /// that fails on a nullish base builds it, so its name and message allocations stay off the
    /// successful read path.
    #[cold]
    #[inline(never)]
    fn nullish_read_error(&mut self, p: &ResidualProgram, object: Value, atom: Atom) -> JsError {
        let property = self.atom_name(atom).to_owned();
        self.nullish_property_error(p, object, Some(&property))
    }

    /// The read of `get_property_chain` once the chain has no link left: a private name that the
    /// brand's home holds reads from there, and any other name is `undefined`.
    fn absent_chain_read(
        &mut self,
        p: &ResidualProgram,
        private_name: bool,
        private_target: Value,
        atom: Atom,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if !private_name {
            if self
                .raw_meta_hook(private_target, super::MetaHook::Index)
                .is_some()
            {
                let key = self.atom_string(atom);
                return self.invoke_meta_index(p, private_target, key);
            }
            return Ok(Value::UNDEFINED);
        }
        let home = self.private_brand_home(p, private_target, atom);
        if let Some(home) = home {
            if let Some(attributes) = self.property_accessor(home, atom) {
                if let Some(getter) = attributes.getter {
                    return self.call_value(p, getter, receiver, &[]);
                }
                return Err(self.private_missing_getter_error(p, atom));
            }
            if let Some(value) = self.own_property(home, atom) {
                return Ok(value);
            }
        }
        Err(self.private_access_error(p, private_target, atom, PrivateAccess::Read))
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
