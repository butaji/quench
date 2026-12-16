//! Property storage descriptors: the object's storage, its integrity, and the storage position a write sets.

use super::*;

impl Object {
    /// The property storage descriptor, assembled from the header and, without inline
    /// storage, the payload.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn properties(&self, extras: &impl ExtrasRead) -> ValueVec {
        self.properties_in(|| self.storage_position(extras))
    }

    /// `properties` of an object without extras, whose storage position is its payload word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn properties_plain(&self) -> ValueVec {
        debug_assert!(!self.has_extras());
        self.properties_in(|| self.payload_position())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn properties_in(&self, position: impl FnOnce() -> u32) -> ValueVec {
        let integrity = self.meta() & VALUE_VEC_INTEGRITY_BITS;
        let (position, aux) = match self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) {
            OBJECT_INLINE_STORAGE => (
                ValueVec::inline_property_storage(ShapeId::from_raw(0)).into_parts().0 & VALUE_VEC_START_BITS,
                self.aux(),
            ),
            bits if bits == (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) => (
                EMPTY_POSITION,
                self.aux() & !(crate::value_vec::INLINE_FORM | Origin::One.aux_bits()),
            ),
            _ => (position(), self.aux()),
        };
        ValueVec::from_parts(integrity | position, aux)
    }

    /// Stores `properties`. A change from inline to other storage overwrites the payload
    /// word that held an inline value, so callers move inline values out first.
    pub(crate) fn set_properties(
        &mut self,
        properties: ValueVec,
        arena: &mut ValueArena,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) {
        let previous = self.shape();
        let next = properties.shape();
        if previous != next {
            // The departure retires the previous shape's layout (`note_shape_transition`), the one
            // `note_shape_layout_change` would retire again.
            arena.note_shape_transition(previous, next);
        } else if self.is_array() || self.properties(extras).into_parts() != properties.into_parts() {
            // Even an identical named-property descriptor can materialize inline array elements.
            self.note_shape_layout_change();
        }
        self.initialize_properties(properties, extras, elements);
    }

    /// Construction before publication has no shape dependents.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn initialize_properties(
        &mut self,
        properties: ValueVec,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) {
        self.materialize_inline_array_elements(elements);
        let (start, auxiliary) = properties.into_parts();
        // Exotic access is a fact of the object, not of the storage that replaces its own.
        // A storage change ends the object's constancy (`note_constant_write`): its readers
        // retire here, and the new word carries no mark.
        self.note_constant_write();
        let (meta, current) = (self.meta(), self.aux());
        let kept = crate::value_vec::EXOTIC_ACCESS;
        let auxiliary = (auxiliary & !crate::value_vec::CONSTANT_FORM) | (current & kept);
        let flags = meta & !(VALUE_VEC_INTEGRITY_BITS | OBJECT_INLINE_STORAGE);
        if properties.has_inline_property_storage() {
            let meta = flags | (start & VALUE_VEC_INTEGRITY_BITS) | OBJECT_INLINE_STORAGE;
            // Inline storage leaves the payload word alone, and its form is decided here.
            let extra_form = if self.has_extras() {
                crate::value_vec::EXTRAS_FORM
            } else {
                0
            };
            let form = OBJECT_INLINE_STORAGE | extra_form;
            self.set_header(meta, (auxiliary & !crate::value_vec::STORAGE_FORM) | form);
        } else {
            self.initialize_out_of_line_properties(
                properties,
                extras,
                elements,
                (flags, start, auxiliary),
            );
        }
    }

    /// The out-of-line half of `initialize_properties`: the properties take a run of their own,
    /// and the header names it. `(flags, start, auxiliary)` are the words that call computed.
    #[cold]
    #[inline(never)]
    fn initialize_out_of_line_properties(
        &mut self,
        properties: ValueVec,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        (flags, start, auxiliary): (u32, u32, u32),
    ) {
        let position = start & VALUE_VEC_START_BITS;
        self.set_header(flags | (start & VALUE_VEC_INTEGRITY_BITS), auxiliary);
        self.set_storage_position(extras, elements, position);
        if properties.is_narrow() {
            // Only a plain object's values take a narrow run: its payload is the position.
            debug_assert!(!self.has_extras() && self.meta() & OBJECT_ARRAY == 0);
            self.payload |= NARROW_RUN_TAG;
        }
        let form = self.storage_form();
        self.set_aux((self.aux() & !crate::value_vec::STORAGE_FORM) | form);
    }
}
