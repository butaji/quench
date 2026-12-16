//! The store barrier's gate, as the staged store reads it.
use super::heap_state::HeapFlags;
use super::{Heap, Object};
use crate::Value;
use crate::staged::StagedRecordSpace;
use quench_edge::ShapeId;
use quench_edge::{Proven, SlotClass};

impl Heap {
    /// Whether a store of `value` into record `record_id` of `space` needs neither the arena's
    /// observation (`ValueArena::tracks`) nor a barrier log (`RecordSpace::store_logs`): the
    /// store's gate (`staged::Stage::store_gate`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn store_unlogged(
        &self,
        space: StagedRecordSpace,
        record_id: u32,
        value: Value,
    ) -> bool {
        // The common store: nothing watches, and the value names no record a log could need.
        if !self.flags.get(HeapFlags::STORE_WATCHED) && value.heap_index().is_none() {
            return true;
        }
        let logs = match space {
            StagedRecordSpace::Object => self.object_records.store_logs(record_id, value),
            StagedRecordSpace::Function => self.function_records.store_logs(record_id, value),
        };
        !self.tracks_slot_values() && !logs
    }

    /// `store_unlogged` of a store whose value's exact class is proven (`quench_edge::class_of`).
    /// A class without a reference logs nothing by type, so no tag of the word is tested; a
    /// reference class asks the record's mark bit alone. Only slot observation remains to ask.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn store_unlogged_proven(
        &self,
        space: StagedRecordSpace,
        record_id: u32,
        class: &Proven<SlotClass>,
    ) -> bool {
        let logs = class.fact().may_reference()
            && match space {
                StagedRecordSpace::Object => self.object_records.store_logs_reference(record_id),
                StagedRecordSpace::Function => self.function_records.store_logs_reference(record_id),
            };
        !self.tracks_slot_values() && !logs
    }

    /// `store_unlogged` of a store whose value the slot's type already holds: slot observation
    /// sees nothing of it, so only the barrier's log is asked.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn held_store_unlogged(
        &self,
        space: StagedRecordSpace,
        record_id: u32,
        value: Value,
    ) -> bool {
        !match space {
            StagedRecordSpace::Object => self.object_records.store_logs(record_id, value),
            StagedRecordSpace::Function => self.function_records.store_logs(record_id, value),
        }
    }

    /// Recomputes `store_watched` after a gate input changed: slot observation
    /// (`track_slot_representations`).
    pub(super) fn refresh_store_watch(&mut self) {
        self.flags
            .set(HeapFlags::STORE_WATCHED, self.properties.tracks());
    }

    /// The word native stores read as their gate (`JsStepHead::store_watch`): `store_watched`,
    /// split into its inputs, slot observation (`STORE_WATCH_TRACKS`). Zero exactly when
    /// `store_watched` is clear.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn store_watch_word(&self) -> usize {
        use crate::staged::layout_offsets::STORE_WATCH_TRACKS;
        if self.properties.tracks() {
            STORE_WATCH_TRACKS as usize
        } else {
            0
        }
    }

    /// Whether an add of `value` at `slot` of `shape` (the add's after-shape) changes no slot
    /// observation: slot values are tracked and the slot's observed type already holds the value's
    /// class and the value's referent (`ValueArena::slot_observation`), so `note_shape_value` would widen nothing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn add_observation_holds(&self, shape: ShapeId, slot: usize, value: Value) -> bool {
        self.properties.tracks()
            && !value.is_deleted()
            && slot < self.properties.shape_length(shape)
            && self.properties.slot_observation(shape, slot).admits(
                || SlotClass::from(value),
                || super::property_writes::direct_referent(&self.object_records, value),
            )
    }

    /// Notes an object's move from shape `previous` to `next` (`ValueArena::note_shape_transition`),
    /// which retires the code that holds `previous` stable past a call.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn note_shape_departure(&mut self, previous: ShapeId, next: ShapeId) {
        self.properties.note_shape_transition(previous, next);
    }

    /// Whether the property arena records its slots' value classes (`ValueArena::tracks`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn tracks_slot_values(&self) -> bool {
        self.properties.tracks()
    }

    /// The first arena value, which a flat run's position offsets (`staged::Table::PropertyValues`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn arena_values_base(&self) -> *const Value {
        self.properties.values_base()
    }

    /// Object record `record_id` for a store that `store_unlogged` admitted.
    ///
    /// # Safety
    /// `record_id` names a live object record, and `&mut self` is exclusive.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn unlogged_object_record(&mut self, record_id: u32) -> *mut Object {
        // SAFETY: the caller's contract; the barrier logs nothing for the admitted store.
        unsafe { self.object_records.get_live_mut_unbarriered(record_id) }
    }

    /// The `Object` part of function record `record_id` for a store that `store_unlogged` admitted.
    ///
    /// # Safety
    /// `record_id` names a live function record, and `&mut self` is exclusive.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn unlogged_function_object(&mut self, record_id: u32) -> *mut Object {
        // SAFETY: the caller's contract; the barrier logs nothing for the admitted store.
        let record: *mut _ = unsafe { self.function_records.get_live_mut_unbarriered(record_id) };
        // SAFETY: a function record holds its `Object` at the layout's offset (`NATIVE_FUNCTION_LAYOUT`).
        unsafe {
            record
                .cast::<u8>()
                .add(super::NATIVE_FUNCTION_LAYOUT.object_offset)
                .cast()
        }
    }
}
