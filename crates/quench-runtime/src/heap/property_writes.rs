//! Property writes: narrow runs, value slots, and the logged, hinted and arena stores.

use super::*;

impl Heap {
    /// Lets promotion and compaction narrow plain objects' property runs: a run whose code
    /// only the interpreter executes (`ExecutionMode::Interpreted`).
    pub fn set_narrow_runs(&mut self, narrow: bool) {
        self.narrow_runs = narrow;
    }

    /// Observes the value before writing the named object's slot.
    #[inline(always)]
    pub(super) fn note_value_slot(&mut self, object: Value, slot: usize, value: Value) {
        if !self.properties.tracks() {
            return;
        }
        if let Some(data) = self.object(object) {
            let shapes = (data.exact_shape(), data.shape());
            note_tracked_slot(&mut self.properties, shapes, slot, value);
        }
        self.settle_widened();
    }

    /// `property_set` of a primitive `value` over a primitive in `slot` of a cell object
    /// (`HeapReference::LegacySlot`, as a RegExp's `lastIndex`): with no reference stored or
    /// overwritten no barrier applies, so the cell is found by one slot read rather than the
    /// record kinds' tests, twice. The caller proves both values primitive.
    pub(crate) fn primitive_cell_property_set(&mut self, object: Value, slot: usize, value: Value) {
        debug_assert!(value.heap_index().is_none());
        let Some(HeapReference::LegacySlot(index)) = object.heap_reference() else {
            return self.property_set(object, slot, value);
        };
        let Self {
            slots, properties, ..
        } = self;
        let Some(data) = slots
            .get_mut(index as usize)
            .and_then(|entry| entry.cell.as_mut())
            .and_then(Cell::object_mut)
        else {
            return self.property_set(object, slot, value);
        };
        debug_assert!(
            data.properties().has_inline_property_storage()
                || properties
                    .get(data.properties(), slot)
                    .is_none_or(|old| old.heap_index().is_none())
        );
        if properties.tracks() {
            note_tracked_slot(properties, (data.exact_shape(), data.shape()), slot, value);
        }
        let vector = data.properties();
        if properties.has_widened() || vector.is_narrow() {
            self.settle_widened();
            return self.store_noted(object, slot, value);
        }
        data.note_value_write(slot);
        if !vector.has_inline_property_storage() {
            properties.set(vector, slot, value);
        } else if !data.store_inline_narrow(slot, value) {
            self.widen_inline_property(object, slot, value);
        }
    }

    pub fn property_set(&mut self, object: Value, slot: usize, value: Value) {
        self.note_value_slot(object, slot, value);
        self.store_noted(object, slot, value);
    }

    /// `property_set`'s store, past the slot's value note and the widened runs' settling.
    fn store_noted(&mut self, object: Value, slot: usize, value: Value) {
        let vector = {
            let data = self
                .object_store_mut(object, value)
                .expect("property owner is an object");
            data.note_value_write(slot);
            let vector = data.properties();
            if !vector.has_inline_property_storage() {
                Some(vector)
            } else if data.store_inline_narrow(slot, value) {
                return;
            } else {
                None
            }
        };
        match vector {
            Some(vector) if vector.is_narrow() => self.narrow_run_set(object, vector, slot, value),
            Some(vector) => self.properties.set(vector, slot, value),
            None => self.widen_inline_property(object, slot, value),
        }
    }

    /// Stores `value` at `slot` of `object`'s narrow run `vector`: in place when the value has a
    /// narrow form, else into the run widened first (`object_mut`). The caller passed the
    /// write barrier.
    #[inline(never)]
    pub(super) fn narrow_run_set(
        &mut self,
        object: Value,
        vector: ValueVec,
        slot: usize,
        value: Value,
    ) {
        assert!(
            slot < self.properties.len(vector),
            "a property store names a slot of its owner"
        );
        if let Some(narrow) = value.to_narrow() {
            // SAFETY: the slot exists (above).
            unsafe { self.properties.narrow_set(vector, slot, narrow) };
            return;
        }
        self.properties.keep_shape_wide(vector);
        let vector = self
            .object_mut(object)
            .expect("property owner is an object")
            .properties();
        self.properties.set(vector, slot, value);
    }

    /// Stores `value` at inline `slot` of `object`, whose payload word cannot hold it: its
    /// values move to the arena. The caller has applied the write barrier.
    #[inline(always)]
    pub(crate) unsafe fn property_set_unchecked(
        &mut self,
        object: Value,
        slot: usize,
        value: Value,
    ) {
        self.note_value_slot(object, slot, value);
        let vector = {
            let data = self
                .object_store_mut(object, value)
                .expect("property owner is an object");
            data.note_value_write(slot);
            let vector = data.properties();
            if !vector.has_inline_property_storage() {
                Some(vector)
            } else if data.store_inline_narrow(slot, value) {
                return;
            } else {
                None
            }
        };
        match vector {
            Some(vector) if vector.is_narrow() => self.narrow_run_set(object, vector, slot, value),
            // SAFETY: the caller proves that the property slot exists.
            Some(vector) => unsafe { self.properties.set_unchecked(vector, slot, value) },
            None => self.widen_inline_property(object, slot, value),
        }
    }
    /// `property_set_unchecked` for the direct object `record_id` names, decoded once: its
    /// values are inline or a flat arena run. Without `LOGS`, `false` leaves a store the
    /// write barrier logs to the caller.
    ///
    /// # Safety
    /// `record_id` names a live object record outside dictionary storage (its exact shape
    /// matched a recorded one) holding a property at `slot`.
    #[inline(always)]
    pub(crate) unsafe fn record_property_set_flat<const LOGS: bool>(
        &mut self,
        record_id: u32,
        slot: usize,
        value: Value,
        layout: PropertyStoreLayout,
    ) -> bool {
        // Without `LOGS`, a store the barrier would log is left to the caller, so this one
        // makes no call; the barrier does nothing for any other.
        if !LOGS {
            if self.object_records.store_logs(record_id, value) {
                return false;
            }
            // SAFETY: the caller proves the record live; the barrier admitted the store.
            return unsafe { self.record_property_set_unlogged(record_id, slot, value, layout) };
        }
        // SAFETY: the caller proves the record live; `&mut self` is exclusive.
        let data = unsafe {
            self.object_records
                .get_live_mut_storing(record_id, value, &self.properties)
        };
        let stored = store_exact_slot(data, &mut self.properties, slot, value, layout);
        self.settle_widened();
        stored
    }

    /// Whether the write barrier logs a store of `value` into the object record `record_id`
    /// (`RecordSpace::store_logs`). A caller runs this once per store and passes the verdict
    /// on: `record_property_set_unlogged` for a store it did not log.
    #[inline(always)]
    pub(crate) fn object_store_logs(&self, record_id: u32, value: Value) -> bool {
        self.object_records.store_logs(record_id, value)
    }

    /// The store of `value` at `slot` of the object record `record_id` with the barrier already
    /// run: `record_property_set_flat::<false>` without a second barrier test, for a store
    /// `object_store_logs` did not log. Changes nothing a barrier would log.
    ///
    /// # Safety
    /// `record_id` names a live object record; `object_store_logs(record_id, value)` is false.
    #[inline(always)]
    pub(crate) unsafe fn record_property_set_unlogged(
        &mut self,
        record_id: u32,
        slot: usize,
        value: Value,
        layout: PropertyStoreLayout,
    ) -> bool {
        // SAFETY: the caller's contract; `&mut self` is exclusive.
        let data = unsafe { self.object_records.get_live_mut_unbarriered(record_id) };
        let stored = store_exact_slot(data, &mut self.properties, slot, value, layout);
        self.settle_widened();
        stored
    }

    /// A tracked arena's store through a lane record's hint, the layout id `hint`
    /// (`Object::hint_shape`) at `slot`: where the record's layout is the hint, its form the
    /// arena's (the payload is the run's start), the barrier logs nothing and the slot's owner
    /// already holds `value`'s class (`ValueArena::held_slot_word`), one owner lookup and one
    /// class test, no join and no settling. Otherwise the unbarriered store, as before; false
    /// leaves the logged or widening store to the caller. The barrier is tested once, here.
    ///
    /// # Safety
    /// `record_id` names a live object record; the hint's slot is one its shape holds.
    #[inline(always)]
    pub(crate) unsafe fn hinted_tracked_store(
        &mut self,
        record_id: u32,
        hint: u32,
        slot: u16,
        value: Value,
    ) -> bool {
        // SAFETY: the caller's contract.
        let record = unsafe { &*self.unlogged_object_record(record_id) };
        if record.layout_id() != hint {
            return false;
        }
        // The barrier's one test for this store: a logged store is the caller's.
        if self.object_store_logs(record_id, value) {
            return false;
        }
        if crate::staged::ic::layout_form(hint) == 0
            // SAFETY: the matched layout's shape holds `slot`, in the arena form; the barrier admitted the store.
            && unsafe { self.held_arena_store(record_id, crate::staged::ic::layout_shape(hint), slot, value) }
        {
            return true;
        }
        // SAFETY: the caller's contract, and the barrier's test above.
        unsafe { self.hinted_store_fallback(record_id, hint, slot, value) }
    }

    /// The rest of `hinted_tracked_store` after its arena store: a packed inline store, or else
    /// the joining store.
    ///
    /// # Safety
    /// As `hinted_tracked_store`, with the barrier's test passed for this store.
    #[cold]
    #[inline(never)]
    pub(super) unsafe fn hinted_store_fallback(
        &mut self,
        record_id: u32,
        hint: u32,
        slot: u16,
        value: Value,
    ) -> bool {
        // SAFETY: the caller's contract.
        let record = unsafe { &*self.unlogged_object_record(record_id) };
        // Packed inline values: where the slot's owner already holds the value's class, the store
        // widens nothing, so it is the value's narrow form into its half of the payload word, which
        // encodes no slot type (`store_exact_slot`'s packed arm, without the join). A widening or
        // unnarrowable store, or a marked object, takes the joining store below.
        if crate::staged::ic::layout_form(hint) == NATIVE_OBJECT_LAYOUT.inline_form && !record.holds_constant_mark()
            // SAFETY: the matched layout's shape holds `slot`.
            && unsafe { self.properties.held_slot_word(crate::staged::ic::layout_shape(hint), usize::from(slot), value) }.is_some()
        {
            if let Some(narrow) = value.to_narrow() {
                // SAFETY: the caller's contract; the layout's form is packed inline storage; the barrier admitted the store.
                let data = unsafe { self.object_records.get_live_mut_unbarriered(record_id) };
                return data.store_packed_narrow(usize::from(slot), Some(narrow));
            }
        }
        // SAFETY: as above; the barrier admitted the store.
        unsafe {
            self.record_property_set_unlogged(
                record_id,
                usize::from(slot),
                value,
                PropertyStoreLayout::Preserve,
            )
        }
    }

    /// The store of `value` at `slot` of the arena-form record `record_id` of exact `shape`
    /// where the slot's owner holds `value`'s class: one owner lookup, one class test, the
    /// encoded write. False changes nothing, for the joining store. The barrier is not tested
    /// here: the caller runs `object_store_logs` and calls this only for a store it did not log.
    ///
    /// # Safety
    /// `record_id` names a live object record of exact `shape` whose values are a plain arena
    /// run (`Object::plain_arena_start`), `shape` holds `slot`, and `object_store_logs(record_id,
    /// value)` is false.
    #[inline(always)]
    pub(crate) unsafe fn held_arena_store(
        &mut self,
        record_id: u32,
        shape: u32,
        slot: u16,
        value: Value,
    ) -> bool {
        // SAFETY: the caller's contract.
        let Some(ty) = (unsafe {
            self.properties
                .held_slot_word(shape, usize::from(slot), value)
        }) else {
            return false;
        };
        // SAFETY: as above; the barrier admitted the write.
        let record = unsafe { &*self.unlogged_object_record(record_id) };
        // A marked object's store retires its readers first (`store_exact_slot`).
        if record.holds_constant_mark() {
            return false;
        }
        let start = record.proved_arena_start();
        // SAFETY: the run holds the shape's slots.
        unsafe {
            self.properties
                .set_flat_at(start, usize::from(slot), value, ty)
        };
        true
    }
}

/// Notes `value` for `slot` of an object whose (exact, current) shapes are `shapes`, where the exact
/// shape is its own and holds the slot: the value tracking `note_slot_value` keeps per shape.
#[inline(always)]
fn note_tracked_slot(
    properties: &mut ValueArena,
    (shape, current): (u32, u32),
    slot: usize,
    value: Value,
) {
    if shape == current && slot < properties.shape_length(shape) {
        properties.note_slot_value(shape, slot, value);
    }
}
