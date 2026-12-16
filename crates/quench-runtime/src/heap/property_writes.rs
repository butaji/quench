//! Property writes: narrow runs, value slots, and the logged, hinted and arena stores.

use super::*;
use crate::typed_ir::{LayoutSet, Referent};
use quench_edge::{LayoutId, Proven, SlotClass, class_of};
use smallvec::SmallVec;
use quench_edge::ShapeId;

impl Heap {
    /// Observes the value before writing the named object's slot.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn note_value_slot(
        &mut self,
        object: Value,
        slot: usize,
        class: &Proven<SlotClass>,
        value: Value,
    ) {
        if !self.properties.tracks() {
            return;
        }
        if let Some(data) = self.object(object) {
            let shape = data.exact_shape();
            if shape == data.shape() && slot < self.properties.shape_length(shape) {
                let referent = self.stored_referent_at(shape, slot, value);
                self.properties.note_slot_class(shape, slot, class, referent);
            }
        }
    }

    /// The referent a store of `value` at `slot` of `shape` joins (`joined_referent`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn stored_referent_at(&self, shape: ShapeId, slot: usize, value: Value) -> Referent {
        joined_referent(&self.object_records, &self.properties, shape, slot, value)
    }

    /// `stored_referent_at` for a store into the object record `record_id` at `slot`, whose
    /// referent gate reads the record's shape. The caller proves `record_id` live.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn record_stored_referent(
        &self,
        record_id: u32,
        slot: usize,
        value: Value,
    ) -> Referent {
        // SAFETY: the caller proves `record_id` names a live object record.
        let shape = unsafe { self.object_records.get_live(record_id) }.shape();
        self.stored_referent_at(shape, slot, value)
    }

    /// The referents the values of `values` join into the slots of `shape`, one per value,
    /// read before any arena borrow. Empty where the arena does not track or no value is a
    /// direct object: `referent_at` then reads every referent as `Unseen`, which joins alike.
    #[inline]
    pub(super) fn stored_referents(
        &self,
        shape: ShapeId,
        values: &[Value],
    ) -> SmallVec<[Referent; INLINE_PROPERTY_COUNT]> {
        let direct = values
            .iter()
            .any(|value| value.direct_object_index().is_some());
        if !self.properties.tracks() || !direct {
            return SmallVec::new();
        }
        values
            .iter()
            .enumerate()
            .map(|(slot, &value)| self.stored_referent_at(shape, slot, value))
            .collect()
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
            slots,
            properties,
            extras_arena: extras,
            element_arena: elements,
            ..
        } = self;
        let Some(data) = slots
            .get_mut(index as usize)
            .and_then(|entry| entry.cell.as_mut())
            .and_then(Cell::object_mut)
        else {
            return self.property_set(object, slot, value);
        };
        debug_assert!(
            data.properties(extras).has_inline_property_storage()
                || properties
                    .get(data.properties(extras), slot)
                    .is_none_or(|old| old.heap_index().is_none())
        );
        let class = class_of(value.to_bits());
        note_tracked_slot_class(properties, data, slot, &class);
        data.note_value_write(extras, slot);
        let vector = data.properties(extras);
        if !vector.has_inline_property_storage() {
            properties.set(vector, slot, value);
        } else if !data.store_inline_narrow(extras, elements, slot, &class) {
            self.property_set(object, slot, value);
        }
    }

    pub fn property_set(&mut self, object: Value, slot: usize, value: Value) {
        let class = class_of(value.to_bits());
        self.note_value_slot(object, slot, &class, value);
        let stored = self
            .object_store_mutation(object, value)
            .expect("property owner is an object")
            .store_value_slot(slot, &class);
        let Err(vector) = stored else {
            return;
        };
        if vector.has_inline_property_storage() {
            self.widen_inline_property(object, slot, value);
        } else if vector.is_narrow() {
            self.narrow_run_set(object, vector, slot, value);
        } else {
            self.properties.set(vector, slot, value);
        }
    }

    /// Stores `value` at `slot` of `object`'s narrow run `vector`: in place when the value has a
    /// narrow form, else into the run widened first (`widened_property_storage`). The caller
    /// passed the write barrier.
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
            .widened_property_storage(object)
            .expect("property owner is an object");
        self.properties.set(vector, slot, value);
    }

    /// Stores `value` at inline `slot` of `object`, whose payload word cannot hold it: its
    /// values move to the arena. The caller has applied the write barrier.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn property_set_unchecked(
        &mut self,
        object: Value,
        slot: usize,
        value: Value,
    ) {
        let class = class_of(value.to_bits());
        self.note_value_slot(object, slot, &class, value);
        let stored = self
            .object_store_mutation(object, value)
            .expect("property owner is an object")
            .store_value_slot(slot, &class);
        let Err(vector) = stored else {
            return;
        };
        if vector.has_inline_property_storage() {
            self.widen_inline_property(object, slot, value);
        } else if vector.is_narrow() {
            self.narrow_run_set(object, vector, slot, value);
        } else {
            // SAFETY: the caller proves that the property slot exists.
            unsafe { self.properties.set_unchecked(vector, slot, value) };
        }
    }
    /// `property_set_unchecked` for the direct object `record_id` names, decoded once: its
    /// values are inline or a flat arena run. Without `LOGS`, `false` leaves a store the
    /// write barrier logs to the caller.
    ///
    /// # Safety
    /// `record_id` names a live object record outside dictionary storage (its exact shape
    /// matched a recorded one) holding a property at `slot`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
        let referent = self.record_stored_referent(record_id, slot, value);
        let stage = crate::staged::Concrete::reading(self);
        let data = unsafe { self.object_records.get_live_mut_storing(record_id, value) };
        store_exact_slot(
            stage,
            data,
            &mut self.properties,
            &mut self.extras_arena,
            &mut self.element_arena,
            slot,
            value,
            layout,
            referent,
        )
    }

    /// Whether the write barrier logs a store of `value` into the object record `record_id`
    /// (`RecordSpace::store_logs`). A caller runs this once per store and passes the verdict
    /// on: `record_property_set_unlogged` for a store it did not log.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn object_store_logs(&self, record_id: u32, value: Value) -> bool {
        self.object_records.store_logs(record_id, value)
    }

    /// The store of `value` at `slot` of the object record `record_id` with the barrier already
    /// run: `record_property_set_flat::<false>` without a second barrier test, for a store
    /// `object_store_logs` did not log. Changes nothing a barrier would log.
    ///
    /// # Safety
    /// `record_id` names a live object record; `object_store_logs(record_id, value)` is false.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn record_property_set_unlogged(
        &mut self,
        record_id: u32,
        slot: usize,
        value: Value,
        layout: PropertyStoreLayout,
    ) -> bool {
        // SAFETY: the caller's contract; `&mut self` is exclusive.
        let referent = self.record_stored_referent(record_id, slot, value);
        let stage = crate::staged::Concrete::reading(self);
        let data = unsafe { self.object_records.get_live_mut_unbarriered(record_id) };
        store_exact_slot(
            stage,
            data,
            &mut self.properties,
            &mut self.extras_arena,
            &mut self.element_arena,
            slot,
            value,
            layout,
            referent,
        )
    }

    /// A tracked arena's store through a lane record's hint, the layout id `hint`
    /// (`Object::hint_layout`) at `slot`: where the record's layout is the hint, its form the
    /// arena's (the payload is the run's start), the barrier logs nothing and the slot's owner
    /// already holds `value`'s class (`ValueArena::held_slot_word`), one owner lookup and one
    /// class test, no join and no settling. Otherwise the unbarriered store, as before; false
    /// leaves the logged or widening store to the caller. The barrier is tested once, here.
    ///
    /// # Safety
    /// `record_id` names a live object record; the hint's slot is one its shape holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn hinted_tracked_store(
        &mut self,
        record_id: u32,
        hint: LayoutId,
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
        hint: LayoutId,
        slot: u16,
        value: Value,
    ) -> bool {
        // SAFETY: the caller's contract; the barrier admitted the store.
        if let Some(stored) = unsafe { self.packed_inline_store(record_id, hint, slot, value) } {
            return stored;
        }
        // SAFETY: as above.
        unsafe {
            self.record_property_set_unlogged(
                record_id,
                usize::from(slot),
                value,
                PropertyStoreLayout::Preserve,
            )
        }
    }

    /// The packed inline arm of `hinted_store_fallback`: where the slot's owner already holds
    /// the value's class, the store widens nothing, so it is the value's narrow form into its
    /// half of the payload word (`store_exact_slot`'s packed arm, without the join). `None` when
    /// the store is a widening or unnarrowable one, or a marked object, and takes the joining
    /// store instead.
    ///
    /// # Safety
    /// As `hinted_store_fallback`.
    unsafe fn packed_inline_store(
        &mut self,
        record_id: u32,
        hint: LayoutId,
        slot: u16,
        value: Value,
    ) -> Option<bool> {
        // SAFETY: the caller's contract.
        let record = unsafe { &*self.unlogged_object_record(record_id) };
        if crate::staged::ic::layout_form(hint) == NATIVE_OBJECT_LAYOUT.inline_form && !record.holds_constant_mark()
            // SAFETY: the matched layout's shape holds `slot`.
            && unsafe {
                self.properties.held_slot_word(
                    crate::staged::ic::layout_shape(hint),
                    usize::from(slot),
                    value,
                    self.stored_referent_at(
                        crate::staged::ic::layout_shape(hint),
                        usize::from(slot),
                        value,
                    ),
                )
            }
            && let Some(narrow) = value.to_narrow()
        {
            // SAFETY: the caller's contract; the layout's form is packed inline storage; the barrier admitted the store.
            let data = unsafe { self.object_records.get_live_mut_unbarriered(record_id) };
            return Some(data.store_packed_narrow(usize::from(slot), Some(narrow)));
        }
        None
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn held_arena_store(
        &mut self,
        record_id: u32,
        shape: ShapeId,
        slot: u16,
        value: Value,
    ) -> bool {
        // SAFETY: the caller's contract.
        if !unsafe {
            self.properties.held_slot_word(
                shape,
                usize::from(slot),
                value,
                self.stored_referent_at(shape, usize::from(slot), value),
            )
        } {
            return false;
        }
        // SAFETY: as above; the barrier admitted the write.
        let record = unsafe { &*self.unlogged_object_record(record_id) };
        // A marked object's store retires its readers first (`store_exact_slot`).
        if record.holds_constant_mark() {
            return false;
        }
        let start = record.proved_arena_start();
        // SAFETY: the run holds the shape's slots.
        unsafe { self.properties.set_flat_at(start, usize::from(slot), value) };
        true
    }
}

/// The referent a store of `value` at `slot` of `shape` joins, read from the object records
/// `records` only where the join can change: `Mixed` where the arena does not track (nothing is
/// joined) or the slot's owner already holds `Mixed` (the join keeps it whatever `value` is),
/// else `direct_referent`. Both answers join alike, so the stored state is the same.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn joined_referent(
    records: &ObjectRecordSpace,
    arena: &ValueArena,
    shape: ShapeId,
    slot: usize,
    value: Value,
) -> Referent {
    if !arena.tracks() || arena.owner_mixed(shape, slot) {
        return Referent::Mixed;
    }
    direct_referent(records, value)
}

/// The referent a store of `value` joins, read from the object records `records`: the layout and
/// exact shape of a direct object, `Mixed` where it is a dictionary object's (whose shape names no
/// layout), and `Unseen` for any other value.
#[inline]
pub(super) fn direct_referent(records: &ObjectRecordSpace, value: Value) -> Referent {
    let Some(record_id) = value.direct_object_index() else {
        return Referent::Unseen;
    };
    // SAFETY: direct-object Values name live records, retired after weak pruning.
    let object = unsafe { records.get_live(record_id) };
    let shape = object.exact_shape();
    if shape == object.shape() {
        Referent::Layouts {
            layouts: LayoutSet::one(object.layout_id()),
            shape,
        }
    } else {
        Referent::Mixed
    }
}

/// Notes the class a write stores at `slot` of `data` with, where the properties track their
/// representations and `data`'s exact shape holds the slot.
fn note_tracked_slot_class(
    properties: &mut ValueArena,
    data: &crate::heap::Object,
    slot: usize,
    class: &Proven<SlotClass>,
) {
    if properties.tracks() {
        let shape = data.exact_shape();
        if shape == data.shape() && slot < properties.shape_length(shape) {
            properties.note_slot_class(shape, slot, class, Referent::Unseen);
        }
    }
}
