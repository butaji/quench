//! Stores into inline slots and appends to property storage: plain and reserved appends, and the wide inline store.

use super::*;

impl Object {

    /// Stores `value` at inline `slot`, moving the inline values into extras when the payload
    /// word cannot hold it.
    #[cfg(test)]
    pub(crate) fn set_inline_property(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        slot: usize,
        value: Value,
    ) {
        // A cached slot past the inline values is a caller bug, not a reason to panic here.
        let class = quench_edge::class_of(value.to_bits());
        if slot < INLINE_PROPERTY_COUNT && !self.store_inline_narrow(extras, elements, slot, &class) {
            self.set_inline_property_wide(extras, elements, slot, value);
        }
    }

    /// Stores the value proved by `class` at inline `slot` unless the payload word holds the inline values and
    /// cannot hold `value`; `false` leaves the object unchanged for the caller to move its
    /// values to the arena.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn store_inline_narrow(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        slot: usize,
        class: &quench_edge::Proven<quench_edge::SlotClass>,
    ) -> bool {
        debug_assert!(self.properties(extras).has_inline_property_storage());
        debug_assert!(slot < INLINE_PROPERTY_COUNT);
        match (self.has_extras(), Value::narrow_of(class)) {
            (false, Some(narrow)) => {
                self.store_payload_narrow(slot, narrow);
                true
            }
            (false, None) => false,
            (true, _) => {
                self.set_inline_property_wide(extras, elements, slot, Value::from_bits(*class.subject()));
                true
            }
        }
    }

    /// Whether a cached add of `value` at `slot`, the length of this object's storage under
    /// a shape outside dictionary storage, to this object, which admits it
    /// (`admits_cached_add`), is a plain append (`append_plain`): the object has no extras,
    /// so it was never a prototype, and its storage takes the value without moving: a narrow
    /// value into a free inline slot, or any value into its arena range's spare capacity.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn admits_plain_append(&self, slot: usize, value: Value) -> bool {
        if self.has_extras() {
            return false;
        }
        if self.meta() & OBJECT_INLINE_STORAGE != 0 {
            return slot < INLINE_PROPERTY_COUNT && value.to_narrow().is_some();
        }
        ValueArena::appends_in_place(self.properties_plain(), slot)
    }

    /// Whether a cached add at `slot`, as for `admits_plain_append`, to this object, which has
    /// no extras, appends into the young run reserved for it past its length's class
    /// (`ValueArena::reserved_room`): the receiver of a constructor whose learned field count
    /// reserved that run (`Heap::reserve_receiver_run`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn admits_reserved_append(&self, properties: &ValueArena, slot: usize) -> bool {
        !self.has_extras()
            && self.meta() & OBJECT_INLINE_STORAGE == 0
            && properties.reserved_room(self.properties_plain(), slot + 1)
    }

    /// Appends `value` at `slot` and moves to `shape`, the add `admits_reserved_append`
    /// admitted: `append_plain` into the reservation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn append_reserved(
        &mut self,
        properties: &mut ValueArena,
        extras: &mut ExtrasArena,
        slot: usize,
        value: Value,
        shape: ShapeId,
        referent: Referent,
    ) {
        properties.note_shape_value(shape, slot, value, referent);
        debug_assert!(self.admits_reserved_append(properties, slot));
        // SAFETY: `admits_reserved_append` found the reservation's room for the value.
        unsafe { properties.push_reserved(self.properties_plain(), slot, value) };
        self.set_shape(shape, properties, extras);
    }

    /// Appends `value` at `slot` and moves to `shape`, the add `admits_plain_append` admitted.
    /// Without extras it was never a prototype; the move still retires shape readers.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn append_plain(
        &mut self,
        properties: &mut ValueArena,
        extras: &mut ExtrasArena,
        slot: usize,
        value: Value,
        shape: ShapeId,
        referent: Referent,
    ) {
        properties.note_shape_value(shape, slot, value, referent);
        debug_assert!(self.admits_plain_append(slot, value));
        match value
            .to_narrow()
            .filter(|_| self.meta() & OBJECT_INLINE_STORAGE != 0)
        {
            Some(narrow) => self.store_payload_narrow(slot, narrow),
            // SAFETY: `admits_plain_append` found the arena range's room for the value.
            None => unsafe { properties.push_in_place(self.properties_plain(), slot, value) },
        }
        self.set_shape(shape, properties, extras);
    }

}
