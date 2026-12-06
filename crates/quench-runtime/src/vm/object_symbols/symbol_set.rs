//! Object symbol-keyed property: symbol set.

use super::*;

impl Vm {
    /// Whether `[[Set]]` of `key` on an object without it that inherits from `prototype` would
    /// meet an accessor or a read-only property, or a prototype whose lookup is not its shape's.
    pub(super) fn chain_intercepts_set(&self, mut prototype: Value, key: PropertyKey) -> bool {
        while !prototype.is_null() {
            let Some(data) = self.core.heap.object_record(prototype) else {
                return true;
            };
            if data.has_side_descriptors() {
                return true;
            }
            if let Some(slot) = self.property_shape_slot(data.shape(), key) {
                return self
                    .slot_attributes(data, slot)
                    .is_none_or(|attributes| attributes.accessor || !attributes.writable);
            }
            prototype = data.proto();
        }
        false
    }

    pub fn set_symbol_property(
        &mut self,
        object: Value,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        self.set_shape_property(object, PropertyKey::symbol(key), value)
    }

    /// `[[Set]]` of a symbol key on its own receiver along a chain of non-Proxy objects, where
    /// every step is a shape fact: an own data property is written, and an absent key is added
    /// once the chain is proved to hold it as neither an accessor nor read-only
    /// (`symbol_write_proofs`). `None` leaves an accessor, a Proxy, a non-extensible receiver
    /// or a primitive to the general path, which runs no guest code before reaching one.
    pub(in crate::vm) fn set_plain_symbol_property(
        &mut self,
        object: Value,
        key: Value,
        value: Value,
    ) -> Option<bool> {
        let symbol = PropertyKey::symbol(key);
        if self.proxy_parts(object).is_some() {
            return None;
        }
        let data = self.object_data(object)?;
        if !data.is_extensible() {
            return None;
        }
        let (shape, proto) = (data.shape(), data.proto());
        if let Some(slot) = self.property_shape_slot(shape, symbol) {
            let attributes = self.slot_attributes(data, slot)?;
            if attributes.accessor {
                return None;
            }
            if attributes.writable {
                self.core.heap.property_set(object, slot, value);
            }
            return Some(attributes.writable);
        }
        self.prove_symbol_add(object, proto, key)?;
        self.create_shape_data_property(object, symbol, value, DEFAULT_DATA_ATTRIBUTES)
            .ok()?;
        Some(true)
    }

    /// Proves that an add of the symbol `key` to `object`, whose prototype is `proto`, meets no
    /// accessor or read-only property on the chain (`symbol_write_proofs`); `None` where the
    /// prototype guard cannot be made.
    fn prove_symbol_add(&mut self, object: Value, proto: Value, key: Value) -> Option<()> {
        if self
            .shape_proofs
            .symbol_write_proofs
            .proof_cell(proto, key)
            .is_some()
        {
            return Some(());
        }
        let guard = self.add_prototype_guard(object, PropertyKey::symbol(key))?;
        // Marking a link that was no prototype yet changes no layout, so the guard holds
        // under the cell made after it.
        if let Some(cell) = self.chain_cell(proto, guard.depth) {
            self.shape_proofs
                .symbol_write_proofs
                .record(proto, key, cell);
        }
        Some(())
    }

    /// `object[key] = value` for a symbol `key` that `set_plain_symbol_property` completes as
    /// a successful write; `false` leaves any other store, unobserved, to the general path.
    pub(in crate::vm) fn try_plain_symbol_set(
        &mut self,
        object: Value,
        key: Value,
        value: Value,
    ) -> bool {
        matches!(self.core.heap.symbol_data(key), Some(symbol) if symbol.kind != crate::heap::SymbolKind::HostPrivate)
            && self.set_plain_symbol_property(object, key, value) == Some(true)
    }

    /// `object[key] = value` for a host-private symbol `key` on a non-Proxy object, as
    /// `set_symbol_property_with_receiver` completes it for its own receiver: an own writable
    /// data property takes the value, and an absent one is defined, not enumerable, on an
    /// extensible object. `false` leaves any other store, unobserved, to the general path.
    pub fn try_host_private_symbol_set(&mut self, object: Value, key: Value, value: Value) -> bool {
        if !self.is_host_private_symbol(key) || self.proxy_parts(object).is_some() {
            return false;
        }
        let Some(data) = self.object_data(object) else {
            return false;
        };
        let symbol = PropertyKey::symbol(key);
        if let Some(slot) = self.property_shape_slot(data.shape(), symbol) {
            let writable = self
                .slot_attributes(data, slot)
                .is_some_and(|attributes| !attributes.accessor && attributes.writable);
            if writable {
                self.core.heap.property_set(object, slot, value);
            }
            return writable;
        }
        data.is_extensible()
            && self
                .create_shape_data_property(object, symbol, value, HOST_PRIVATE_DATA_ATTRIBUTES)
                .is_ok()
    }

    /// `try_plain_symbol_set` at lane site `site` by the step the site recorded for the
    /// receiver's shape (`record_site_symbol_set`): the same store, or the same add, that
    /// `set_plain_symbol_property` makes for an extensible receiver of that shape and, for an
    /// add, prototype. `false` for any other write.
    #[inline(always)]
    pub fn site_symbol_set(
        &mut self,
        site: usize,
        object: Value,
        key: Value,
        value: Value,
    ) -> bool {
        use super::super::symbol_write_proof::SymbolWriteStep;
        let Some(data) = self.core.heap.ordinary_object(object) else {
            return false;
        };
        if !data.is_extensible() {
            return false;
        }
        match self
            .shape_proofs
            .symbol_write_proofs
            .site_step(site, data.shape(), key)
        {
            Some(SymbolWriteStep::Replace(slot)) => {
                self.core.heap.property_set(object, slot as usize, value)
            }
            Some(SymbolWriteStep::Add { prototype, target }) if data.proto() == prototype => {
                self.core.heap.property_add(object, value, target);
            }
            _ => return false,
        }
        true
    }

    /// `try_plain_symbol_set` at lane site `site`, recording the step it made for
    /// `site_symbol_set`: a store to a writable own data slot, or the add a write proof
    /// admitted, on an extensible receiver whose shapes are not dictionaries.
    pub fn try_site_symbol_set(
        &mut self,
        site: usize,
        object: Value,
        key: Value,
        value: Value,
    ) -> bool {
        let before = self.core.heap.ordinary_object(object).map(Object::shape);
        if !self.try_plain_symbol_set(object, key, value) {
            return false;
        }
        if let Some(before) = before
            && let Some((step, cell)) = self.symbol_write_step(object, before, key)
        {
            self.shape_proofs
                .symbol_write_proofs
                .record_site_step(site, before, key, cell, step);
        }
        true
    }

    /// The step `try_site_symbol_set` records for `key` written to `object`, which had shape
    /// `before` and holds the write now: the store of a writable own data slot, or the add a
    /// write proof admits. `None` where the receiver is not an extensible ordinary object of
    /// non-dictionary shapes, or no step is proved.
    fn symbol_write_step(
        &mut self,
        object: Value,
        before: u32,
        key: Value,
    ) -> Option<(
        super::super::symbol_write_proof::SymbolWriteStep,
        crate::heap::ChainCell,
    )> {
        use super::super::symbol_write_proof::SymbolWriteStep;
        let data = self.core.heap.ordinary_object(object)?;
        let (after, prototype) = (data.shape(), data.proto());
        if !data.is_extensible()
            || self.shape_is_dictionary(before)
            || self.shape_is_dictionary(after)
        {
            return None;
        }
        if after != before {
            let cell = self
                .shape_proofs
                .symbol_write_proofs
                .proof_cell(prototype, key)?;
            return Some((
                SymbolWriteStep::Add {
                    prototype,
                    target: after,
                },
                cell,
            ));
        }
        let slot = self.property_shape_slot(before, PropertyKey::symbol(key))?;
        if !self.writable_own_data_slot(data, slot) {
            return None;
        }
        // An own slot reads no prototype: the cell of no chain.
        let cell = self.chain_cell(prototype, 0)?;
        Some((SymbolWriteStep::Replace(slot as u32), cell))
    }

    /// Whether `slot` of `data` is an own data property a store may overwrite.
    fn writable_own_data_slot(&self, data: &Object, slot: usize) -> bool {
        self.slot_attributes(data, slot)
            .is_some_and(|attributes| !attributes.accessor && attributes.writable)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn set_symbol_property_with_receiver(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        value: Value,
        receiver: Value,
    ) -> Result<bool, JsError> {
        if self.is_wasm_gc_object(target) {
            return Err(self.wasm_gc_opaque_error(p));
        }
        if self.is_host_private_symbol(key) {
            return self.set_host_private_symbol(p, target, key, value, receiver);
        }
        if target == receiver
            && let Some(succeeded) = self.set_plain_symbol_property(target, key, value)
        {
            return Ok(succeeded);
        }
        self.set_symbol_rooted(p, target, key, value, receiver)
    }

    /// The chain and receiver steps of `set_symbol_property_with_receiver`, with its operands
    /// rooted while the chain's setters and Proxy traps run.
    fn set_symbol_rooted(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        value: Value,
        receiver: Value,
    ) -> Result<bool, JsError> {
        let target_root = self.core.heap.root(target);
        let key_root = self.core.heap.root(key);
        let value_root = self.core.heap.root(value);
        let receiver_root = self.core.heap.root(receiver);
        let outcome = (|| {
            if let Some(result) =
                self.set_symbol_on_chain(p, target, key, key_root, value_root, receiver_root)?
            {
                return Ok(result);
            }
            self.set_symbol_on_receiver(
                p,
                receiver,
                key,
                value,
                key_root,
                value_root,
                receiver_root,
            )
        })();
        for root in [target_root, key_root, value_root, receiver_root] {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// `[[Set]]` of a host-private symbol `key`: the own property of `target` decides when it
    /// has one, and the value is then defined on the receiver.
    fn set_host_private_symbol(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        value: Value,
        receiver: Value,
    ) -> Result<bool, JsError> {
        if matches!(self.core.heap.get(target), Some(Cell::Proxy { .. })) {
            return Ok(false);
        }
        let own = self.ordinary_own_property(p, target, key)?;
        if let Some((_, attributes)) = own {
            if attributes.accessor {
                if let Some(setter) = attributes.setter.filter(|value| !value.is_undefined()) {
                    self.call_value(p, setter, receiver, &[value])?;
                    return Ok(true);
                }
                return Ok(false);
            }
            if !attributes.writable {
                return Ok(false);
            }
        }
        if !self.is_object_like(receiver)
            || matches!(self.core.heap.get(receiver), Some(Cell::Proxy { .. }))
        {
            return Ok(false);
        }
        let descriptor = self.host_private_value_descriptor(receiver, key, value);
        self.define_own_property_record(p, receiver, key, descriptor)
    }

    /// The descriptor that defines a host-private symbol's `value`: a value alone over an existing property, else a non-enumerable data property.
    fn host_private_value_descriptor(
        &self,
        receiver: Value,
        key: Value,
        value: Value,
    ) -> super::super::object_descriptors::PropertyDescriptorRecord {
        if self.symbol_property(receiver, key).is_some() {
            super::super::object_descriptors::PropertyDescriptorRecord::value(value)
        } else {
            let mut descriptor =
                super::super::object_descriptors::PropertyDescriptorRecord::data(value);
            descriptor.enumerable = Some(false);
            descriptor
        }
    }

    /// Walks the prototype chain from `target` for the symbol `key`. `Some` is the result the
    /// set already reached (a Proxy's `[[Set]]`, a setter's call, or a read-only property);
    /// `None` leaves the write to the receiver, at a writable own data property or past the chain.
    fn set_symbol_on_chain(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        key_root: crate::heap::RootId,
        value_root: crate::heap::RootId,
        receiver_root: crate::heap::RootId,
    ) -> Result<Option<bool>, JsError> {
        let mut current = target;
        loop {
            if let Some(parts) = self.proxy_parts(current) {
                return self
                    .set_symbol_through_proxy(p, parts, key_root, value_root, receiver_root)
                    .map(Some);
            }
            // A symbol key on a non-Proxy object: the own property's value and
            // attributes, without the descriptor object `[[GetOwnProperty]]` would build.
            if let Some((_, attributes)) = self.ordinary_own_property(p, current, key)? {
                if attributes.accessor {
                    return self
                        .call_symbol_setter(p, attributes.setter, receiver_root, value_root)
                        .map(Some);
                }
                if !attributes.writable {
                    return Ok(Some(false));
                }
                return Ok(None);
            }
            current = self.object_get_prototype_of(p, current)?;
            if current.is_null() {
                return Ok(None);
            }
        }
    }

    /// `[[Set]]` of a symbol through a Proxy `(target, handler)`, with the rooted key, value and
    /// receiver.
    fn set_symbol_through_proxy(
        &mut self,
        p: &ResidualProgram,
        (target, handler): (Value, Value),
        key_root: crate::heap::RootId,
        value_root: crate::heap::RootId,
        receiver_root: crate::heap::RootId,
    ) -> Result<bool, JsError> {
        let receiver = self.core.heap.root_value(receiver_root).unwrap();
        let key = PropertyKey::symbol(self.core.heap.root_value(key_root).unwrap());
        let value = self.core.heap.root_value(value_root).unwrap();
        self.proxy_set(p, target, handler, receiver, key, value)
    }

    /// Calls the setter of an accessor a symbol `[[Set]]` met, with the receiver and the value;
    /// `false` when the accessor has no setter.
    fn call_symbol_setter(
        &mut self,
        p: &ResidualProgram,
        setter: Option<Value>,
        receiver_root: crate::heap::RootId,
        value_root: crate::heap::RootId,
    ) -> Result<bool, JsError> {
        let Some(setter) = setter.filter(|setter| !setter.is_undefined()) else {
            return Ok(false);
        };
        self.call_value(
            p,
            setter,
            self.core.heap.root_value(receiver_root).unwrap(),
            &[self.core.heap.root_value(value_root).unwrap()],
        )?;
        Ok(true)
    }

    /// The write of `set_symbol_property_with_receiver` once the chain leaves it to the
    /// receiver: a Proxy receiver takes the data property, an ordinary one only where its own
    /// property is writable, or absent and extensible.
    fn set_symbol_on_receiver(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        key: Value,
        value: Value,
        key_root: crate::heap::RootId,
        value_root: crate::heap::RootId,
        receiver_root: crate::heap::RootId,
    ) -> Result<bool, JsError> {
        if !self.is_object_like(receiver) {
            return Ok(false);
        }
        if matches!(self.core.heap.get(receiver), Some(Cell::Proxy { .. })) {
            return self.set_receiver_proxy_data_property(
                p,
                self.core.heap.root_value(receiver_root).unwrap(),
                PropertyKey::symbol(self.core.heap.root_value(key_root).unwrap()),
                self.core.heap.root_value(value_root).unwrap(),
            );
        }
        if let Some(attributes) = self.property_attributes(receiver, PropertyKey::symbol(key)) {
            if attributes.accessor || !attributes.writable {
                return Ok(false);
            }
        } else if self.symbol_property(receiver, key).is_none()
            && !self
                .object_data(receiver)
                .is_some_and(Object::is_extensible)
        {
            return Ok(false);
        }
        self.set_symbol_property(receiver, key, value)?;
        Ok(true)
    }
}
