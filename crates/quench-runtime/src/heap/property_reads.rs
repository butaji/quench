//! Property reads and the write barrier: sparse reads, flat and shaped slot reads, and the field hits the caches use.

use super::*;

impl Heap {
    #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
    #[inline]
    pub(crate) fn record_vm_gc_phase(&mut self, phase: usize, started: std::time::Instant) {
        self.gc_profile.vm_phase_nanos[phase] += started.elapsed().as_nanos() as u64;
    }
    #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
    #[inline]
    pub(crate) const fn gc_profile(&self) -> GcProfile {
        self.gc_profile
    }
    #[inline]
    pub(crate) fn sparse_get(&self, array: Value, index: usize) -> Option<Value> {
        self.sparse_arrays
            .as_ref()?
            .get(&array)?
            .values
            .get(&index)
            .copied()
    }
    /// The length an array's sparse elements give it, if it has any. Inline where no array
    /// has any, which every `length` read meets first.
    #[inline(always)]
    pub(crate) fn sparse_length(&self, array: Value) -> Option<usize> {
        let arrays = self.sparse_arrays.as_ref()?;
        Self::sparse_entry_length(arrays, array)
    }
    #[inline(never)]
    pub(super) fn sparse_entry_length(
        arrays: &FxHashMap<Value, SparseElements>,
        array: Value,
    ) -> Option<usize> {
        arrays.get(&array).map(|elements| elements.length)
    }
    /// The write barrier for an edge stored outside `owner`'s own storage (sparse elements,
    /// owner-attached VM tables): `owner` is logged as if it had been written.
    pub(crate) fn write_barrier(&mut self, owner: Value) {
        match owner.heap_reference() {
            Some(HeapReference::LegacySlot(index)) => self.remember(index as usize),
            // Strings and vectors are immutable and hold no edges, so nothing is ever stored
            // into them.
            Some(
                HeapReference::StringRecord(_)
                | HeapReference::V128Record(_)
                | HeapReference::SymbolRecord(_),
            )
            | None => {}
            Some(reference) => self.record_write_barrier(reference),
        }
    }

    /// `write_barrier` of a record of one of the record spaces, by its space. The legacy slot and
    /// the immutable kinds are `write_barrier`'s own.
    pub(super) fn record_write_barrier(&mut self, reference: HeapReference) {
        match reference {
            HeapReference::ObjectRecord(record_id) => {
                self.object_records.barrier(record_id, &self.properties)
            }
            HeapReference::ArrayRecord(record_id) => {
                self.array_records.barrier(record_id, &self.properties)
            }
            HeapReference::FunctionRecord(record_id) => {
                self.function_records.barrier(record_id, &self.properties)
            }
            HeapReference::PromiseRecord(record_id) => {
                self.promise_records.barrier(record_id, &self.properties)
            }
            HeapReference::AwaitRecord(record_id) => {
                self.await_records.barrier(record_id, &self.properties)
            }
            HeapReference::EnvironmentRecord(record_id) => self
                .environment_records
                .barrier(record_id, &self.properties),
            HeapReference::IteratorRecord(record_id) => {
                self.iterator_records.barrier(record_id, &self.properties)
            }
            HeapReference::CollectionRecord(record_id) => {
                self.collection_records.barrier(record_id, &self.properties)
            }
            HeapReference::WasmGcRecord(record_id) => {
                self.wasm_gc_records.barrier(record_id, &self.properties)
            }
            _ => {}
        }
    }
    #[inline(always)]
    pub fn property_get(&self, object: &Object, slot: usize) -> Option<Value> {
        let value = match object.properties().has_inline_property_storage() {
            true if slot < INLINE_PROPERTY_COUNT => object.inline_property(slot),
            true => None,
            false => self.properties.get(object.properties(), slot),
        }?;
        (!value.is_deleted()).then_some(value)
    }
    /// `property_get_unchecked` that leaves a dictionary's storage to the caller's slower path
    /// (`ValueArena::get_shaped`), so a cache hit makes no call.
    ///
    /// # Safety
    /// As for `property_get_unchecked`.
    #[inline(always)]
    pub unsafe fn property_get_shaped(&self, object: &Object, slot: usize) -> Option<Value> {
        // As `property_get_flat`, for an object outside dictionary storage.
        if let Some(start) = object.plain_shaped_start() {
            // SAFETY: the caller proves that the property slot exists.
            return Some(unsafe { self.properties.get_flat_at(start, slot) });
        }
        if let Some(value) = object.inline_property(slot) {
            Some(value)
        } else {
            // SAFETY: the caller proves that the property slot exists.
            unsafe { self.properties.get_shaped(object.properties(), slot) }
        }
    }
    /// `property_get_unchecked` of an object outside dictionary storage, as an exact shape
    /// match proves (`Object::exact_shape`).
    ///
    /// # Safety
    /// The slot exists and the object is not in dictionary storage.
    #[inline(always)]
    pub(crate) unsafe fn property_get_flat(&self, object: &Object, slot: usize) -> Value {
        // SAFETY: the caller proves the exact slot exists.
        unsafe { read_exact_slot(object, &self.properties, slot) }
    }
    /// The own field a hint (`shape`, `slot`) proves of `object`, `None` on another exact shape.
    /// # Safety
    /// As for `property_get_flat`, where the shape matches.
    #[inline(always)]
    pub(crate) unsafe fn own_field_hit(
        &self,
        object: &Object,
        shape: u32,
        slot: u16,
    ) -> Option<Value> {
        // SAFETY: the caller's; the staged hit takes the arena form first, on one compare.
        unsafe {
            crate::staged::concrete_own_field_hit(
                object,
                self.properties.values_base(),
                shape,
                slot,
            )
        }
    }
    /// `own_field_hit` of the global object, whose values may live behind extras
    /// (`staged::concrete_global_field_hit`).
    /// # Safety
    /// As for `own_field_hit`.
    #[inline(always)]
    pub(crate) unsafe fn global_field_hit(
        &self,
        object: &Object,
        shape: u32,
        slot: u16,
    ) -> Option<Value> {
        unsafe {
            crate::staged::concrete_global_field_hit(
                object,
                self.properties.values_base(),
                shape,
                slot,
            )
        }
    }
    /// `own_field_hit` through a lane record's own-field hint (`Object::hint_shape`): `None`
    /// on another exact shape or storage form.
    /// # Safety
    /// As for `own_field_hit`.
    #[inline(always)]
    pub(crate) unsafe fn own_field_hint_hit<const FORM: u32>(
        &self,
        object: &Object,
        hint: u32,
        slot: u16,
    ) -> Option<Value> {
        unsafe {
            crate::staged::concrete_hinted_own_field_hit::<FORM>(
                object,
                self.properties.values_base(),
                hint,
                slot,
            )
        }
    }
    /// `property_get_flat` of a prototype holder, whose values usually live behind extras
    /// (`Object::extras_storage_start`), read without first testing the forms a holder
    /// seldom has.
    ///
    /// # Safety
    /// As for `property_get_flat`.
    #[inline(always)]
    pub(crate) unsafe fn holder_property_get_flat(&self, holder: &Object, slot: usize) -> Value {
        if let Some(start) = holder.extras_storage_start() {
            debug_assert!(
                !holder.properties().is_dictionary(),
                "the caller matched an exact shape"
            );
            // SAFETY: the caller proves the slot exists outside dictionary storage.
            return unsafe { self.properties.get_flat_at(start, slot) };
        }
        // SAFETY: as the caller guarantees.
        unsafe { self.property_get_flat(holder, slot) }
    }
    #[inline(always)]
    pub(crate) unsafe fn property_get_unchecked(&self, object: &Object, slot: usize) -> Value {
        if let Some(value) = object.inline_property(slot) {
            value
        } else {
            // SAFETY: the caller proves that the property slot exists.
            unsafe { self.properties.get_unchecked(object.properties(), slot) }
        }
    }

    /// Pointer to an initialized flat property slot. Inline and dictionary-backed objects
    /// decline because their slots require representation conversion or a table update.
    ///
    /// # Safety
    /// The object's exact shape and slot were guarded by the caller. The caller must keep the
    /// object rooted and prevent allocation, collection, reentry, storage changes, or type
    /// re-admission while using the pointer. Every stored value must fit `writes`. Direct stores must not install
    /// a heap reference without the write barrier.
    #[inline(always)]
    pub(crate) unsafe fn flat_property_mut_ptr_unchecked(
        &mut self,
        object: Value,
        slot: usize,
        writes: crate::typed_ir::Type,
    ) -> Option<*mut Value> {
        let data = self.object(object)?;
        let vector = data.properties();
        let shape = data.shape();
        if vector.has_inline_property_storage()
            || vector.is_dictionary()
            || vector.is_narrow()
            || slot >= self.properties.len(vector)
        {
            return None;
        }
        // A widening can retire an active caller. Decline before exposing a raw
        // writer so its existing call/OSR miss leaves before any guest effect.
        if !self.admit_slot_writes(shape, slot, writes) {
            return None;
        }
        // SAFETY: shape/slot and storage lifetime are the caller's obligations above.
        Some(unsafe { self.properties.flat_mut_ptr_unchecked(vector, slot) })
    }

    /// `property_set` of each of `values` at slot `0..INLINE_PROPERTY_COUNT` of `object`,
    /// whose shape has those slots, with one lookup and one write barrier: one payload store
    /// when they pack there (`Object::store_packed_inline_values`), the arena's slots when
    /// they live there, else `property_set` of each.
    pub(crate) fn set_leading_properties(
        &mut self,
        object: Value,
        values: [Value; INLINE_PROPERTY_COUNT],
    ) {
        for (slot, value) in values.into_iter().enumerate() {
            self.note_value_slot(object, slot, value);
        }
        // The barrier remembers the owner of any reference stored; one test covers each.
        let stored = values
            .into_iter()
            .find(|value| value.heap_index().is_some())
            .unwrap_or(Value::UNDEFINED);
        let data = self
            .object_store_mut(object, stored)
            .expect("property owner is an object");
        data.note_constant_write();
        if data.store_packed_inline_values(values) {
            return;
        }
        let vector = data.properties();
        if vector.has_inline_property_storage() || vector.is_narrow() {
            for (slot, value) in values.into_iter().enumerate() {
                self.property_set(object, slot, value);
            }
            return;
        }
        for (slot, value) in values.into_iter().enumerate() {
            self.properties.set(vector, slot, value);
        }
    }
}
