//! The storage form bits of an object's auxiliary word, and the layout hints a cache checks.

use super::*;

impl Object {
    /// The whole auxiliary word, its storage form (`storage_form`) included: what a lane
    /// record's own-field hint holds (`Vm::form_hint`), so that one compare proves the exact
    /// shape, no dictionary, no exotic access and where the values live. Every cache records
    /// `exact_shape`, which leaves the form out.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn guard_word(&self) -> u64 {
        u64::from(self.layout)
    }

    #[quench_macros::test_visible]
    /// What a lane record's own-field hint and a call memo's step hold: the record's layout id
    /// (`layout_id`), so that one compare of the record's own word, with no table load, proves
    /// its exact shape, storage form, prototype link and flags. The auxiliary word a hint names
    /// is `heap::layouts::auxiliary(hint)`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn hint_layout(&self) -> LayoutId {
        debug_assert_eq!(
            self.aux() & crate::value_vec::STORAGE_FORM,
            self.storage_form()
        );
        self.layout_id()
    }

    /// The storage-form bits of the auxiliary word (`value_vec::STORAGE_FORM`) the header's
    /// inline flag and the payload's extras tag decide. The word keeps them current: every
    /// change of either (`initialize_properties`, `extras_mut`) rewrites them, and the
    /// constructors that write the header words directly derive them the same way.
    /// Whether the payload word names a narrow run (`NARROW_RUN_TAG` beside its start): only
    /// a plain object's payload outside inline storage is a start; inline values, an array's
    /// backing and an extras word are other words.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn holds_narrow_run(&self) -> bool {
        self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) == 0
            && self.payload >> u32::BITS == NARROW_RUN_TAG >> u32::BITS
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn storage_form(&self) -> u32 {
        let extras = if self.has_extras() {
            crate::value_vec::EXTRAS_FORM
        } else {
            0
        };
        let narrow = if self.holds_narrow_run() {
            crate::value_vec::NARROW_FORM
        } else {
            0
        };
        (self.meta() & OBJECT_INLINE_STORAGE) | extras | narrow
    }

}
