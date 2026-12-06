//! Ordinary [[Set]] for named properties: the receiver walk, data and accessor creation, and proxy and typed-array receivers.

use super::*;

impl Vm {
    pub fn set_property(&mut self, object: Value, atom: Atom, value: Value) -> Result<(), JsError> {
        self.set_shape_property(object, PropertyKey::string(atom), value)
    }

    /// `set_property`, then `set_property_attributes`: the host's way to install a property
    /// with chosen attributes. An absent data property is created with them in one shape.
    pub fn set_property_with_attributes(
        &mut self,
        object: Value,
        atom: Atom,
        value: Value,
        attributes: PropertyAttributes,
    ) -> Result<(), JsError> {
        let key = PropertyKey::string(atom);
        if let Some(data) = DataAttributes::of(attributes)
            && let Some(object_data) = self.object_data(object)
            && self.property_shape_slot(object_data.shape(), key).is_none()
        {
            self.create_shape_data_property(object, key, value, data)?;
            if data != DEFAULT_DATA_ATTRIBUTES {
                self.invalidate_method_caches_for_key(key);
            }
            return Ok(());
        }
        self.set_property(object, atom, value)?;
        self.set_property_attributes(object, key, attributes);
        Ok(())
    }

    /// ECMAScript `OrdinarySet` with an explicit receiver. This is the shared
    /// write authority used by `Reflect.set` and `super` references: lookup is
    /// performed on `target`, while a writable data property is created or
    /// updated on `receiver`.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn set_property_with_receiver(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
        value: Value,
        receiver: Value,
    ) -> Result<bool, JsError> {
        if target == receiver && self.set_plain_named_property(target, atom, value).is_some() {
            return Ok(true);
        }
        if self.is_wasm_gc_object(target) {
            return Err(self.wasm_gc_opaque_error(p));
        }
        let _stack = self.enter_stack()?;
        if self.is_private_name(atom) {
            self.check_private_brand(p, target, atom)?;
            if self.set_private_field_value(p, target, atom, value) {
                return Ok(true);
            }
        }
        let in_range = match self.typed_array_target_set(p, target, receiver, atom, value)? {
            TypedArrayTargetSet::Settled(done) => return Ok(done),
            TypedArrayTargetSet::InRange => true,
            TypedArrayTargetSet::Ordinary => false,
        };
        if let Some((proxy, handler)) = self.proxy_parts(target) {
            return self.proxy_set(
                p,
                proxy,
                handler,
                receiver,
                PropertyKey::string(atom),
                value,
            );
        }
        self.evaluate_deferred_namespace_for_key(p, target, Some(PropertyKey::string(atom)))?;
        let found = match self.ordinary_set_owner(p, target, receiver, atom, value, in_range)? {
            OrdinarySetOwner::Settled(done) => return Ok(done),
            OrdinarySetOwner::Found(found) => found,
        };
        self.set_on_receiver(p, target, receiver, atom, value, found)
    }

    /// The typed array step of `set_property_with_receiver` on its target.
    pub(super) fn typed_array_target_set(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Result<TypedArrayTargetSet, JsError> {
        use super::object_descriptors::TypedArrayIndexKey;
        if !matches!(self.heap.get(target), Some(Cell::TypedArray { .. })) {
            return Ok(TypedArrayTargetSet::Ordinary);
        }
        match Self::typed_array_index_key(self.atom_name(atom)) {
            TypedArrayIndexKey::Index(index) => {
                if target == receiver {
                    return self
                        .typed_array_set(p, target, index, value)
                        .map(TypedArrayTargetSet::Settled);
                }
                if self
                    .typed_array_length(target)
                    .is_some_and(|length| index < length)
                {
                    Ok(TypedArrayTargetSet::InRange)
                } else {
                    Ok(TypedArrayTargetSet::Settled(true))
                }
            }
            TypedArrayIndexKey::Invalid => {
                if target == receiver
                    && let Some(kind) = self.typed_array_kind(target)
                {
                    self.typed_array_convert_value(p, kind, value)?;
                }
                Ok(TypedArrayTargetSet::Settled(true))
            }
            TypedArrayIndexKey::NotCanonical => Ok(TypedArrayTargetSet::Ordinary),
        }
    }

    /// The prototype walk of `set_property_with_receiver`: the object on the target's chain that
    /// holds `atom`, with its attributes. `in_range` means the target's typed array already holds it.
    pub(super) fn ordinary_set_owner(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        receiver: Value,
        atom: Atom,
        value: Value,
        in_range: bool,
    ) -> Result<OrdinarySetOwner, JsError> {
        let mut found = in_range.then_some((target, DEFAULT_PROPERTY_ATTRIBUTES));
        let mut current = target;
        while found.is_none() {
            match self.ordinary_set_level(p, current, receiver, atom, value)? {
                OrdinarySetLevel::Settled(done) => return Ok(OrdinarySetOwner::Settled(done)),
                OrdinarySetLevel::Held(attributes) => {
                    found = Some((current, attributes));
                    break;
                }
                OrdinarySetLevel::Next(next) => current = next,
                OrdinarySetLevel::End => break,
            }
        }
        if let Some(done) = self.settle_found_owner(p, found, receiver, value)? {
            return Ok(OrdinarySetOwner::Settled(done));
        }
        Ok(OrdinarySetOwner::Found(found))
    }

    /// One level of `ordinary_set_owner`, at `current`.
    pub(super) fn ordinary_set_level(
        &mut self,
        p: &ResidualProgram,
        current: Value,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Result<OrdinarySetLevel, JsError> {
        if let Some(level) = self.typed_array_level(p, current, receiver, atom, value)? {
            return Ok(level);
        }
        if let Some((target, handler)) = self.proxy_parts(current) {
            return self
                .proxy_set(
                    p,
                    target,
                    handler,
                    receiver,
                    PropertyKey::string(atom),
                    value,
                )
                .map(OrdinarySetLevel::Settled);
        }
        if let Some(attributes) = self.own_held_attributes(current, atom) {
            return Ok(OrdinarySetLevel::Held(attributes));
        }
        let Some(data) = self.object_data(current) else {
            return Ok(OrdinarySetLevel::End);
        };
        let next = data.proto();
        if next.is_null() {
            return Ok(OrdinarySetLevel::End);
        }
        Ok(OrdinarySetLevel::Next(next))
    }

    /// The typed array part of `ordinary_set_level`: `None` where `current` does not decide the
    /// name by its typed array.
    pub(super) fn typed_array_level(
        &mut self,
        p: &ResidualProgram,
        current: Value,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Result<Option<OrdinarySetLevel>, JsError> {
        use super::object_descriptors::TypedArrayIndexKey;
        if !matches!(self.heap.get(current), Some(Cell::TypedArray { .. })) {
            return Ok(None);
        }
        let level = match Self::typed_array_index_key(self.atom_name(atom)) {
            TypedArrayIndexKey::Index(index) if current == receiver => {
                OrdinarySetLevel::Settled(self.typed_array_set(p, current, index, value)?)
            }
            TypedArrayIndexKey::Invalid if current == receiver => {
                if let Some(kind) = self.typed_array_kind(current) {
                    self.typed_array_convert_value(p, kind, value)?;
                }
                OrdinarySetLevel::Settled(true)
            }
            TypedArrayIndexKey::Index(index)
                if self
                    .typed_array_length(current)
                    .is_some_and(|length| index < length) =>
            {
                OrdinarySetLevel::Held(DEFAULT_PROPERTY_ATTRIBUTES)
            }
            TypedArrayIndexKey::Index(_) | TypedArrayIndexKey::Invalid => {
                OrdinarySetLevel::Settled(true)
            }
            TypedArrayIndexKey::NotCanonical => return Ok(None),
        };
        Ok(Some(level))
    }

    /// The attributes of the own property `atom` of `current` that `ordinary_set_level` finds held.
    pub(super) fn own_held_attributes(
        &self,
        current: Value,
        atom: Atom,
    ) -> Option<PropertyAttributes> {
        if self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            && let Some(index) = super::object_static::array_index(self.atom_name(atom))
        {
            return self.own_index_attributes(current, index as usize, Some(atom));
        }
        let own_slot = self.own_shape_slot(current, atom);
        self.property_attributes_at(current, PropertyKey::string(atom), own_slot)
            .filter(|attributes| {
                attributes.accessor || self.own_property_at(current, atom, own_slot).is_some()
            })
    }

    /// The write `found` settles before the receiver: a setter call, or a refusal of a read-only
    /// data property. `None` where the write goes on to the receiver.
    pub(super) fn settle_found_owner(
        &mut self,
        p: &ResidualProgram,
        found: Option<(Value, PropertyAttributes)>,
        receiver: Value,
        value: Value,
    ) -> Result<Option<bool>, JsError> {
        let Some((_, attributes)) = found else {
            return Ok(None);
        };
        if attributes.accessor {
            let Some(setter) = attributes.setter else {
                return Ok(Some(false));
            };
            self.call_value(p, setter, receiver, &[value])?;
            return Ok(Some(true));
        }
        if !attributes.writable {
            return Ok(Some(false));
        }
        Ok(None)
    }

    /// The receiver half of `set_property_with_receiver`: the data property is created or updated
    /// on the receiver, unless the receiver refuses it.
    pub(super) fn set_on_receiver(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        receiver: Value,
        atom: Atom,
        value: Value,
        found: Option<(Value, PropertyAttributes)>,
    ) -> Result<bool, JsError> {
        let receiver = self.descriptor_forwarding_target(receiver);
        if self
            .object_data(receiver)
            .is_some_and(Object::is_module_namespace)
        {
            return self.set_module_namespace_receiver(p, receiver, atom, value);
        }
        if !self.is_object_like(receiver) {
            return Ok(false);
        }
        if let Some(done) = self.exotic_receiver_set(p, receiver, atom, value) {
            return done;
        }
        let new_property = self.receiver_new_property(target, receiver, atom, found);
        if !new_property
            && let Some(attributes) = self.property_attributes(receiver, PropertyKey::string(atom))
            && (attributes.accessor || !attributes.writable)
        {
            return Ok(false);
        }
        self.define_receiver_data_property(p, receiver, atom, value, new_property)
    }

    /// Whether the write of `set_on_receiver` creates the property on `receiver`: the owner it found
    /// is the receiver itself, or the receiver does not hold the name.
    pub(super) fn receiver_new_property(
        &self,
        target: Value,
        receiver: Value,
        atom: Atom,
        found: Option<(Value, PropertyAttributes)>,
    ) -> bool {
        if target == receiver {
            found.is_none_or(|(owner, _)| owner != receiver)
        } else {
            self.own_property(receiver, atom).is_none()
        }
    }

    /// The write `set_on_receiver` makes to an exotic receiver, a typed array or a proxy: `None` where
    /// the receiver is ordinary, or a typed array's name is not one of its indices.
    pub(super) fn exotic_receiver_set(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Option<Result<bool, JsError>> {
        if let Some(done) = self.typed_array_receiver_set(p, receiver, atom, value) {
            return Some(done);
        }
        if matches!(self.heap.get(receiver), Some(Cell::Proxy { .. })) {
            return Some(self.set_receiver_proxy_data_property(
                p,
                receiver,
                PropertyKey::string(atom),
                value,
            ));
        }
        None
    }

    /// The typed array step of `set_on_receiver`, when the receiver is a typed array and the name
    /// is one of its indices; `None` otherwise.
    pub(super) fn typed_array_receiver_set(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Option<Result<bool, JsError>> {
        use super::object_descriptors::TypedArrayIndexKey;
        if !matches!(self.heap.get(receiver), Some(Cell::TypedArray { .. })) {
            return None;
        }
        match Self::typed_array_index_key(self.atom_name(atom)) {
            TypedArrayIndexKey::Index(index)
                if self
                    .typed_array_length(receiver)
                    .is_some_and(|length| index < length) =>
            {
                Some(self.typed_array_set(p, receiver, index, value))
            }
            TypedArrayIndexKey::Index(_) | TypedArrayIndexKey::Invalid => Some(Ok(false)),
            TypedArrayIndexKey::NotCanonical => None,
        }
    }

    /// The module namespace receiver of `set_on_receiver`: the write succeeds only when the value
    /// already is the namespace's binding.
    pub(super) fn set_module_namespace_receiver(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Result<bool, JsError> {
        let key = self.heap.alloc_string(self.atom_value(atom));
        let descriptor = self.object_get_own_property_descriptor(p, &[receiver, key])?;
        if descriptor.is_undefined() {
            return Ok(false);
        }
        let current = self
            .descriptor_field(p, descriptor, self.runtime_atoms.value)?
            .unwrap_or(Value::UNDEFINED);
        Ok(self.same_value(current, value))
    }

    pub(super) fn define_receiver_data_property(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        value: Value,
        new_property: bool,
    ) -> Result<bool, JsError> {
        if let Some(defined) = self.define_receiver_array_data_property(p, receiver, atom, value)? {
            return Ok(defined);
        }
        // A String wrapper receiver's own index is read-only (`string_wrapper`).
        if self
            .string_wrapper_index(receiver, PropertyKey::string(atom))
            .is_some()
            || (new_property
                && !self
                    .object_data(receiver)
                    .is_some_and(Object::is_extensible))
        {
            return Ok(false);
        }
        if new_property {
            self.create_shape_property(receiver, PropertyKey::string(atom), value)?;
        } else {
            self.set_shape_property(receiver, PropertyKey::string(atom), value)?;
        }
        self.mirror_global_var_property_write(receiver, atom, value);
        Ok(true)
    }

    pub(super) fn define_receiver_array_data_property(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Result<Option<bool>, JsError> {
        if !self.heap.array(receiver).is_some() {
            return Ok(None);
        }
        if atom == self.length_atom
            && !self
                .object_data(receiver)
                .is_some_and(Object::is_arguments_object)
        {
            return self.set_array_length(p, receiver, value).map(Some);
        }
        let Some(index) = super::object_static::array_index(self.atom_name(atom)) else {
            return Ok(None);
        };
        if let Some(attributes) = self.array_descriptor(receiver, index as usize) {
            if attributes.accessor {
                if let Some(setter) = attributes.setter {
                    self.call_value(p, setter, receiver, &[value])?;
                    return Ok(Some(true));
                }
                return Ok(Some(false));
            }
            if !attributes.writable {
                return Ok(Some(false));
            }
        }
        Ok(Some(self.set_array_element(
            receiver,
            index as usize,
            value,
        )))
    }

    pub(in crate::vm) fn set_receiver_proxy_data_property(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        property: PropertyKey,
        value: Value,
    ) -> Result<bool, JsError> {
        let key = match property {
            PropertyKey::String(atom) => self.heap.alloc_string(self.atom_value(atom)),
            PropertyKey::Symbol(key) => key,
            PropertyKey::Private(..) => {
                unreachable!("private keys cannot reach Proxy DefineOwnProperty")
            }
        };
        let receiver = self.heap.root(receiver);
        let key = self.heap.root(key);
        let value = self.heap.root(value);
        let outcome = (|| {
            let current = self.object_get_own_property_descriptor(
                p,
                &[
                    self.heap.root_value(receiver).unwrap(),
                    self.heap.root_value(key).unwrap(),
                ],
            )?;
            let Some(descriptor) = self.receiver_proxy_descriptor(p, current, value)? else {
                return Ok(false);
            };
            self.define_own_property_record(
                p,
                self.heap.root_value(receiver).unwrap(),
                self.heap.root_value(key).unwrap(),
                descriptor,
            )
        })();
        for root in [receiver, key, value] {
            self.heap.release_root(root);
        }
        outcome
    }

    /// The descriptor `set_receiver_proxy_data_property` defines with the rooted `value` over the
    /// receiver's own descriptor `current`: the value alone for an absent property, or for an
    /// existing writable data property. `None` where that existing property refuses the write.
    pub(super) fn receiver_proxy_descriptor(
        &mut self,
        p: &ResidualProgram,
        current: Value,
        value: crate::heap::RootId,
    ) -> Result<Option<super::object_descriptors::PropertyDescriptorRecord>, JsError> {
        if current.is_undefined() {
            return Ok(Some(
                super::object_descriptors::PropertyDescriptorRecord::data(
                    self.heap.root_value(value).unwrap(),
                ),
            ));
        }
        if self
            .descriptor_field(p, current, self.runtime_atoms.get)?
            .is_some()
            || self
                .descriptor_field(p, current, self.runtime_atoms.set)?
                .is_some()
            || !self.descriptor_flag(current, self.runtime_atoms.writable)
        {
            return Ok(None);
        }
        Ok(Some(
            super::object_descriptors::PropertyDescriptorRecord::value(
                self.heap.root_value(value).unwrap(),
            ),
        ))
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn set_shape_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<(), JsError> {
        let (slot, old) = {
            let data = self
                .object_data(object)
                .ok_or_else(|| JsError("property write on non-object".into()))?;
            let slot = self.property_shape_slot(data.shape(), key);
            let old = slot.and_then(|slot| self.heap.property_get(data, slot));
            (slot, old)
        };
        self.check_property_key_write(object, key, old.is_some())?;
        match slot {
            Some(slot) => self.write_shape_slot(object, key, slot, old, value),
            None => return self.create_shape_property(object, key, value),
        }
        Ok(())
    }

    /// Create a shape-backed property after proving its absence.
    pub(super) fn create_shape_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<(), JsError> {
        self.create_shape_data_property(object, key, value, DEFAULT_DATA_ATTRIBUTES)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn create_shape_data_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
        attributes: DataAttributes,
    ) -> Result<(), JsError> {
        let shape = self
            .object_data(object)
            .ok_or_else(|| JsError("property write on non-object".into()))?
            .shape();
        self.check_property_key_write(object, key, false)?;
        let next_shape = self.transition_data_property_shape(shape, key, attributes);
        self.heap.property_add(object, value, next_shape);
        if let PropertyKey::String(atom) = key
            && self.method_caches_may_name(atom)
        {
            self.invalidate_method_caches_for_prototype_add(object, atom);
        }
        Ok(())
    }

    /// A new accessor property, reaching the shape `set_shape_property` then
    /// `set_property_attributes` would: the default data add, then the descriptor transition
    /// of its slot, without looking the just-added slot up again or writing it twice.
    /// Re-exports (`__createBinding`, `__export`) define these by the thousand.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn create_shape_accessor_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        attributes: PropertyAttributes,
    ) -> Result<(), JsError> {
        debug_assert!(
            attributes.accessor,
            "an accessor property has accessor attributes"
        );
        let shape = self
            .object_data(object)
            .ok_or_else(|| JsError("property write on non-object".into()))?
            .shape();
        self.check_property_key_write(object, key, false)?;
        let slot = u32::try_from(self.shapes[shape as usize].storage_len())
            .expect("object property index exceeds u32");
        let added = self.transition_data_property_shape(shape, key, DEFAULT_DATA_ATTRIBUTES);
        let recorded = ShapeAttributes::record(attributes, &mut self.shape_accessors);
        let next_shape = self.append_cached_shape_transition(
            added,
            ShapeTransition::Descriptor {
                slot,
                attributes: recorded,
            },
        );
        let value = self.slot_accessor_value(attributes, recorded);
        self.heap.property_add(object, value, next_shape);
        // A getter and setter pair is held by the shape's accessor table, not by the slot, so
        // the add's store passes no barrier for it: the owner is logged as a descriptor
        // transition logs it, or a minor collection frees the young functions.
        if recorded.table_accessors() {
            self.heap.write_barrier(object);
        }
        if let PropertyKey::String(atom) = key
            && self.method_caches_may_name(atom)
        {
            self.invalidate_method_caches_for_prototype_add(object, atom);
        }
        self.invalidate_method_caches_for_key(key);
        Ok(())
    }
}
