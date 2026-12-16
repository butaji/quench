//! Plain storage starts: the arena start of an object whose values live in the arena, from its payload word.

use quench_edge::ShapeId;
use super::*;

impl Object {
    /// The storage start of an object whose values live in the arena and that has no
    /// extras: its payload word is then that start alone (`set_properties`), and its upper
    /// half is zero, which an extras word (`EXTRAS_TAG`) never is. `None` for inline storage
    /// or extras, whose start `storage_position` decodes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn plain_storage_start(&self) -> Option<usize> {
        // An array's word is its backing; one with values in the arena has extras.
        let plain = self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) == 0
            && self.payload >> u32::BITS == 0;
        debug_assert!(!plain || !self.has_extras());
        plain.then_some(self.payload as usize)
    }
    /// `hinted_plain_start` of a narrow run (`value_vec::NARROW_FORM`): the run's first word
    /// where the layout id equals `hint` (`hint_layout`), a narrow form without inline storage
    /// or extras, so slot `i` is half `i` of the run counted in `u32`s from twice that word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn formed_narrow_start(&self, hint: LayoutId) -> Option<usize> {
        use crate::value_vec::{NARROW_FORM, STORAGE_FORM};
        let narrow = self.layout_id() == hint
            && super::super::layouts::auxiliary(hint) & STORAGE_FORM == NARROW_FORM
            && self.payload >> u32::BITS == NARROW_RUN_TAG >> u32::BITS;
        narrow.then_some(self.payload as u32 as usize)
    }

    /// The arena storage start of an object whose layout's form a hint proved the arena form
    /// (`staged::ic::layout_form` 0): its payload word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn proved_arena_start(&self) -> usize {
        debug_assert_eq!(self.plain_arena_start(), Some(self.payload as usize));
        self.payload as usize
    }

    /// The arena storage start of an object whose auxiliary word is `shape` whole, an exact
    /// shape, which only the arena form's word equals; `None` for any other word or form.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn formed_plain_start(&self, shape: ShapeId) -> Option<usize> {
        // The arena form (`STORAGE_FORM` clear) has neither inline storage nor extras, so the
        // payload is the start (`plain_arena_start`) once the whole word matches.
        let plain = shape.raw() & crate::value_vec::STORAGE_FORM == 0 && self.aux() == shape.raw();
        debug_assert!(!plain || self.plain_arena_start() == Some(self.payload as usize));
        plain.then_some(self.payload as usize)
    }

    /// `plain_storage_start` as one compare of the payload: a start never exceeds
    /// `VALUE_VEC_START_BITS`, and an extras word always does, so without inline storage a
    /// payload at most that bound is the start itself.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn plain_arena_start(&self) -> Option<usize> {
        let plain = self.meta() & OBJECT_INLINE_STORAGE == 0
            && self.payload <= u64::from(VALUE_VEC_START_BITS);
        debug_assert_eq!(
            plain.then_some(self.payload as usize),
            self.plain_storage_start()
        );
        plain.then_some(self.payload as usize)
    }

    /// The storage form of a plain object's values: `PackedInline`, or `Arena` for a flat run in the property arena, read
    /// by the compiled tiers' class receivers (`Vm::class_prototypes`). `None` for a dictionary or an object with extras.
    pub fn plain_property_storage(&self) -> Option<PlainPropertyStorage> {
        if self.has_extras() || self.properties_plain().is_dictionary() {
            return None;
        }
        Some(
            if self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) == OBJECT_INLINE_STORAGE {
                PlainPropertyStorage::PackedInline
            } else {
                PlainPropertyStorage::Arena
            },
        )
    }

}
