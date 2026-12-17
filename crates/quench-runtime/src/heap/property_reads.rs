//! Property reads and the write barrier: sparse reads, flat and shaped slot reads, and the field hits the caches use.

use quench_edge::class_of;
use super::*;
use quench_edge::{LayoutId, ShapeId};

impl Heap {
    #[inline]
    pub(crate) fn sparse_get(&self, object: Value, index: usize) -> Option<Value> {
        self.object(object)?.sparse(&self.extras_arena)?.values.get(&index).copied()
    }
    /// The length an object's sparse elements give it, if it has any: one past their highest
    /// index, or an array's length past its dense part.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    #[quench_macros::test_visible]
    pub(crate) fn sparse_length(&self, object: Value) -> Option<usize> {
        self.object(object)?.sparse(&self.extras_arena).map(|sparse| sparse.length)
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
            HeapReference::ObjectRecord(record_id) => self.object_records.barrier(record_id),
            HeapReference::ArrayRecord(record_id) => self.array_records.barrier(record_id),
            HeapReference::FunctionRecord(record_id) => self.function_records.barrier(record_id),
            HeapReference::PromiseRecord(record_id) => self.promise_records.barrier(record_id),
            HeapReference::AwaitRecord(record_id) => self.await_records.barrier(record_id),
            HeapReference::EnvironmentRecord(record_id) => {
                self.environment_records.barrier(record_id)
            }
            HeapReference::IteratorRecord(record_id) => self.iterator_records.barrier(record_id),
            HeapReference::CollectionRecord(record_id) => {
                self.collection_records.barrier(record_id)
            }
            HeapReference::WasmGcRecord(record_id) => self.wasm_gc_records.barrier(record_id),
            _ => {}
        }
    }
    /// Whether a slot of `object`'s shape holds `undefined`, read off its values alone; true
    /// for an object in dictionary storage, whose slots its shape does not number.
    pub(crate) fn may_hold_undefined_value(&self, object: &Object) -> bool {
        let shape = object.exact_shape();
        shape != object.shape()
            || (0..self.properties.shape_length(shape))
                .map(self.property_reader(object))
                .any(|value| value.is_some_and(Value::is_undefined))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn property_get(&self, object: &Object, slot: usize) -> Option<Value> {
        self.property_reader(object)(slot)
    }

    /// `object`'s first `count` slot values as one slice when its storage is a flat run
    /// (`ValueArena::flat_values`); `None` for inline, narrow, or dictionary storage. The values
    /// are raw: a deleted slot holds the deleted marker, which the caller reads as `undefined`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn flat_property_slice(&self, object: &Object, count: usize) -> Option<&[Value]> {
        self.properties.flat_values(object.properties(&self.extras_arena), count)
    }

    /// Specialize reads to one owner's storage. The shared borrows keep both
    /// the descriptor and its run stable until the last slot is read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn property_reader<'a>(
        &'a self,
        object: &'a Object,
    ) -> impl Fn(usize) -> Option<Value> + 'a {
        let storage = object.properties(&self.extras_arena);
        move |slot| {
            let value = match storage.has_inline_property_storage() {
                true if slot < INLINE_PROPERTY_COUNT => object.inline_property(&self.extras_arena, slot),
                true => None,
                false => self.properties.get(storage, slot),
            }?;
            (!value.is_deleted()).then_some(value)
        }
    }

    /// `property_get_unchecked` that leaves a dictionary's storage to the caller's slower path
    /// (`ValueArena::get_shaped`), so a cache hit makes no call.
    ///
    /// # Safety
    /// As for `property_get_unchecked`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn property_get_shaped(&self, object: &Object, slot: usize) -> Option<Value> {
        // As `property_get_flat`, for an object outside dictionary storage.
        if let Some(start) = object.plain_shaped_start() {
            // SAFETY: the caller proves that the property slot exists.
            return Some(unsafe { self.properties.get_flat_at(start, slot) });
        }
        if let Some(value) = object.inline_property(&self.extras_arena, slot) {
            Some(value)
        } else {
            // SAFETY: the caller proves that the property slot exists.
            unsafe {
                self.properties
                    .get_shaped(object.properties(&self.extras_arena), slot)
            }
        }
    }
    /// `property_get_unchecked` of an object outside dictionary storage, as an exact shape
    /// match proves (`Object::exact_shape`).
    ///
    /// # Safety
    /// The slot exists and the object is not in dictionary storage.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn property_get_flat(&self, object: &Object, slot: usize) -> Value {
        // SAFETY: the caller proves the exact slot exists.
        unsafe { read_exact_slot(object, crate::staged::Concrete::reading(self), slot) }
    }
    /// The own field a hint (`shape`, `slot`) proves of `object`, `None` on another exact shape.
    /// # Safety
    /// As for `property_get_flat`, where the shape matches.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn own_field_hit(
        &self,
        object: &Object,
        shape: ShapeId,
        slot: u16,
    ) -> Option<Value> {
        // SAFETY: the caller's; the staged hit takes the arena form first, on one compare.
        unsafe {
            crate::staged::concrete_own_field_hit(
                object,
                self,
                shape,
                slot,
            )
        }
    }
    /// `own_field_hit` of the global object, whose values may live behind extras
    /// (`staged::concrete_global_field_hit`).
    /// # Safety
    /// As for `own_field_hit`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn global_field_hit(
        &self,
        object: &Object,
        shape: ShapeId,
        slot: u16,
    ) -> Option<Value> {
        unsafe {
            crate::staged::concrete_global_field_hit(
                object,
                self,
                shape,
                slot,
            )
        }
    }
    /// `own_field_hit` through a lane record's own-field hint (`Object::hint_layout`): `None`
    /// on another exact shape or storage form.
    /// # Safety
    /// As for `own_field_hit`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn own_field_hint_hit<const FORM: u32>(
        &self,
        object: &Object,
        hint: LayoutId,
        slot: u16,
    ) -> Option<Value> {
        unsafe {
            crate::staged::concrete_hinted_own_field_hit::<FORM>(
                object,
                self,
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn holder_property_get_flat(&self, holder: &Object, slot: usize) -> Value {
        if let Some(start) = holder.extras_storage_start(&self.extras_arena) {
            debug_assert!(
                !holder.properties(&self.extras_arena).is_dictionary(),
                "the caller matched an exact shape"
            );
            // SAFETY: the caller proves the slot exists outside dictionary storage.
            return unsafe { self.properties.get_flat_at(start, slot) };
        }
        // SAFETY: as the caller guarantees.
        unsafe { self.property_get_flat(holder, slot) }
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn property_get_unchecked(&self, object: &Object, slot: usize) -> Value {
        if let Some(value) = object.inline_property(&self.extras_arena, slot) {
            value
        } else {
            // SAFETY: the caller proves that the property slot exists.
            unsafe {
                self.properties
                    .get_unchecked(object.properties(&self.extras_arena), slot)
            }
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn flat_property_mut_ptr_unchecked(
        &mut self,
        object: Value,
        slot: usize,
        writes: crate::typed_ir::Type,
    ) -> Option<*mut Value> {
        let data = self.object(object)?;
        let vector = data.properties(&self.extras_arena);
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
            let class = class_of(value.to_bits());
            self.note_value_slot(object, slot, &class, value);
        }
        // The barrier remembers the owner of any reference stored; one test covers each.
        let stored = values
            .into_iter()
            .find(|value| value.heap_index().is_some())
            .unwrap_or(Value::UNDEFINED);
        let packed = self
            .object_store_mutation(object, stored)
            .expect("property owner is an object")
            .store_packed_inline_values(values);
        if packed {
            return;
        }
        let vector = self
            .object(object)
            .expect("property owner is an object")
            .properties(&self.extras_arena);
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
