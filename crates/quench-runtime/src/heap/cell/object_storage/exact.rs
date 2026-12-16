//! Exact storage forms: the form an object's values are stored in, and stores into the extended and packed forms.

use super::*;

impl Object {

    /// Where the values of an object outside dictionary storage live, decoded from its
    /// payload word once (`ExactStorage`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn exact_storage(&self) -> ExactStorage {
        // The auxiliary word's form bits, which the shape compare already loaded, stand for
        // the header's inline flag and the payload's extras tag (`storage_form`).
        let form = self.aux() & crate::value_vec::STORAGE_FORM;
        debug_assert_eq!(form, self.storage_form());
        match form {
            0 => ExactStorage::Plain(self.payload_position() as usize),
            crate::value_vec::INLINE_FORM => ExactStorage::PackedInline,
            crate::value_vec::NARROW_FORM => ExactStorage::Narrow,
            _ => ExactStorage::Extended {
                inline: form & crate::value_vec::INLINE_FORM != 0,
            },
        }
    }

    /// Stores a value's narrow form `narrow` (`Value::to_narrow`) into inline `slot` of a
    /// `PackedInline` object (`exact_storage`), that half of the payload word; `false` for a
    /// value without one, changing nothing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn store_packed_narrow(&mut self, slot: usize, narrow: Option<u32>) -> bool {
        debug_assert!(matches!(self.exact_storage(), ExactStorage::PackedInline));
        narrow
            .map(|narrow| self.store_payload_narrow(slot, narrow))
            .is_some()
    }

    /// Stores `value` into inline `slot` of an `Extended` object (`exact_storage`), whose
    /// extras hold its inline values.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn store_extended_inline(
        &mut self,
        extras: &mut ExtrasArena,
        slot: usize,
        value: Value,
    ) {
        self.extras_mut_existing(extras)
            .expect("an extended object has extras")
            .inline_properties[slot] = value;
    }

    /// `set_inline_property` into extras: the object has them, or `value` has no narrow form.
    #[cold]
    pub(in crate::heap::cell) fn set_inline_property_wide(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        slot: usize,
        value: Value,
    ) {
        let mut values = self.inline_values(extras);
        values[slot] = value;
        self.store_inline_values(extras, elements, values);
    }

}
