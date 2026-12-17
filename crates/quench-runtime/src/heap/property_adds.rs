//! Property adds: the appends that move an object to its next shape.

use super::*;
use super::property_writes::joined_referent;
use quench_edge::ShapeId;
use quench_rows::SlotIndex;
use crate::typed_ir::Referent;

impl Heap {
    /// Whether the arena keeps slot representations, which observe every store (`ValueArena::tracks`).
    #[inline]
    pub fn tracks_slot_representations(&self) -> bool {
        self.properties.tracks()
    }
    /// `record_property_set_flat` with the write barrier for an object outside the object
    /// records (an array record, as a Lua table, or a RegExp, Map, Date or any other object in
    /// a slot cell) whose exact shape is `shape`: one owner lookup; `false` leaves any other
    /// value to the caller unchanged.
    ///
    /// # Safety
    /// `shape` is a shape outside dictionary storage holding a property at `slot`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn cell_property_set_exact(
        &mut self,
        object: Value,
        shape: ShapeId,
        slot: usize,
        value: Value,
        layout: PropertyStoreLayout,
    ) -> bool {
        match object.heap_reference() {
            Some(HeapReference::LegacySlot(index)) => {
                self.legacy_property_set_exact(index as usize, shape, slot, value, layout)
            }
            Some(HeapReference::ArrayRecord(id)) => {
                self.array_property_set_exact(id, shape, slot, value, layout)
            }
            _ => false,
        }
    }

    /// `cell_property_set_exact` for the legacy cell at `index`.
    #[inline]
    fn legacy_property_set_exact(
        &mut self,
        index: usize,
        shape: ShapeId,
        slot: usize,
        value: Value,
        layout: PropertyStoreLayout,
    ) -> bool {
        let stage = crate::staged::Concrete::reading(self);
        let Self {
            slots,
            properties,
            object_records,
            extras_arena: extras,
            element_arena: elements,
            ..
        } = &mut *self;
        let referent = joined_referent(object_records, properties, shape, slot, value);
        let Some(data) = slots
            .get_mut(index)
            .and_then(|slot| slot.cell.as_mut())
            .and_then(Cell::object_mut)
        else {
            return false;
        };
        if data.exact_shape() != shape {
            // Carries the exotic bit: a match proves it ordinary.
            return false;
        }
        let stored = store_exact_slot(stage, data, properties, extras, elements, slot, value, layout, referent);
        if stored && value.heap_index().is_some() {
            self.remember(index);
        }
        stored
    }

    /// `cell_property_set_exact` for the array record `id`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn array_property_set_exact(
        &mut self,
        id: u32,
        shape: ShapeId,
        slot: usize,
        value: Value,
        layout: PropertyStoreLayout,
    ) -> bool {
        let stage = crate::staged::Concrete::reading(self);
        let Self {
            array_records,
            object_records,
            properties,
            extras_arena: extras,
            element_arena: elements,
            ..
        } = &mut *self;
        let referent = joined_referent(object_records, properties, shape, slot, value);
        // SAFETY: an array reference names a live record; the borrow passes the barrier
        // `value` needs.
        let data = unsafe { array_records.get_live_mut_storing(id, value) };
        // Carries the exotic bit: a match proves the store ordinary.
        data.exact_shape() == shape
            && store_exact_slot(stage, data, properties, extras, elements, slot, value, layout, referent)
    }

    /// Appends `value` as the next property of `object`, which moves to `shape`, whose
    /// storage length is one more than the object's: inline while the values fit, otherwise
    /// in the arena, into which the add that outgrows the inline values moves them. One owner
    /// lookup, which passes the write barrier only for a stored reference; the arena borrow
    /// is disjoint from the owner.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn property_add(&mut self, object: Value, value: Value, shape: ShapeId) {
        let slot = SlotIndex::from_usize(self.storage_len(object));
        self.record_property_add_at(object, slot, value, shape);
    }

    /// The storage length of the property owner `object`: the slot an add to it appends at.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn storage_len(&self, object: Value) -> usize {
        let data = self.object(object).expect("property owner is an object");
        self.properties.len(data.properties(&self.extras_arena))
    }

    /// Append at the slot supplied by the owner or a cached shape transition.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn record_property_add_at(
        &mut self,
        object: Value,
        slot: SlotIndex,
        value: Value,
        shape: ShapeId,
    ) {
        self.record_property_add_wanting(object, slot.index(), value, shape, 0);
    }

    /// `record_property_add_at` whose move, if the add makes one, takes the run capacity `want`
    /// (`ValueArena::grow`); zero takes the next class.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn record_property_add_wanting(
        &mut self,
        object: Value,
        slot: usize,
        value: Value,
        shape: ShapeId,
        want: usize,
    ) {
        let referent = self.stored_referent_at(shape, slot, value);
        let Some(record_id) = object.direct_object_index() else {
            let (data, properties, extras, elements) = self
                .object_arenas_mut(object)
                .expect("property owner is an object");
            debug_assert_eq!(slot, properties.len(data.properties(extras)));
            return append_property(data, properties, extras, elements, slot, value, shape, 0, referent);
        };
        let Self {
            object_records,
            properties,
            extras_arena: extras,
            element_arena: elements,
            ..
        } = &mut *self;
        // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
        let data = unsafe { object_records.get_live_mut_storing(record_id, value) };
        debug_assert_eq!(slot, properties.len(data.properties(extras)));
        append_property(data, properties, extras, elements, slot, value, shape, want, referent);
    }

    /// The run of adds `steps` to `object` from slot `slot`, its storage length: each value
    /// stored as its own add would store it, the object publishing only the last step's shape,
    /// once (`append_properties`), its storage moved at most to the capacity `want`.
    pub(crate) fn record_properties_add(
        &mut self,
        object: Value,
        slot: usize,
        steps: &[AddStep],
        want: usize,
    ) {
        let referents: smallvec::SmallVec<[Referent; INLINE_PROPERTY_COUNT]> =
            if self.properties.tracks() {
                steps
                    .iter()
                    .enumerate()
                    .map(|(index, step)| self.stored_referent_at(step.shape, slot + index, step.value))
                    .collect()
            } else {
                smallvec::SmallVec::new()
            };
        let Some(record_id) = object.direct_object_index() else {
            let (data, properties, extras, elements) = self
                .object_arenas_mut(object)
                .expect("property owner is an object");
            debug_assert_eq!(slot, properties.len(data.properties(extras)));
            return append_properties(data, properties, extras, elements, slot, steps, want, &referents);
        };
        // The barrier remembers the record once for the run where any value is a reference.
        let last = steps
            .iter()
            .map(|step| step.value)
            .find(|value| value.heap_index().is_some())
            .unwrap_or(Value::UNDEFINED);
        let Self {
            object_records,
            properties,
            extras_arena: extras,
            element_arena: elements,
            ..
        } = &mut *self;
        // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
        let data = unsafe { object_records.get_live_mut_storing(record_id, last) };
        debug_assert_eq!(slot, properties.len(data.properties(extras)));
        append_properties(data, properties, extras, elements, slot, steps, want, &referents);
    }

    /// `record_property_add_at` out of line, for an add whose storage moves or whose store
    /// the write barrier logs, so a caller's plain appends keep their code call-free. `want` is
    /// the arena capacity the moved run reserves (`Vm::predicted_run_capacity`): the run takes
    /// the size the shape tree predicts for the object instead of only the next class, so an
    /// object that grows by several properties moves once rather than at each class.
    #[inline(never)]
    pub(crate) fn record_property_add_moving(
        &mut self,
        object: Value,
        slot: usize,
        value: Value,
        shape: ShapeId,
        want: usize,
    ) {
        self.record_property_add_wanting(object, slot, value, shape, want);
    }

    /// `record_property_add_at` of an add the record admits as a plain append
    /// (`Object::admits_plain_append`): the store into storage that does not move. A store
    /// the write barrier would log is left to the caller (`false`, nothing changed), as for
    /// `record_property_set_flat`, so this one makes no call.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn record_property_append_plain(
        &mut self,
        record_id: u32,
        slot: usize,
        value: Value,
        shape: ShapeId,
    ) -> bool {
        let referent = self.stored_referent_at(shape, slot, value);
        self.append_unlogged(record_id, value, |data, properties, extras| {
            data.append_plain(properties, extras, slot, value, shape, referent);
            true
        })
    }

    /// The append `append` makes to object record `record_id`'s data over the property arena,
    /// answering whether it stored `value`. A store the write barrier would log is left to the
    /// caller (`false`, nothing changed).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn append_unlogged(
        &mut self,
        record_id: u32,
        value: Value,
        append: impl FnOnce(&mut Object, &mut ValueArena, &mut ExtrasArena) -> bool,
    ) -> bool {
        if self.object_records.store_logs(record_id, value) {
            return false;
        }
        let Self {
            object_records,
            properties,
            extras_arena,
            ..
        } = &mut *self;
        // SAFETY: the caller read the record from a direct-object Value; `&mut self` is
        // exclusive, and the barrier logs nothing for this store.
        let data = unsafe { object_records.get_live_mut_unbarriered(record_id) };
        append(data, properties, extras_arena)
    }
}
