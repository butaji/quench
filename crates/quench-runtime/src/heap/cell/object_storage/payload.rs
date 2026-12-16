//! Raw access to the payload word's inline halves; the raw-pointer sites of the inline values.
#![allow(dangerous_implicit_autorefs)]
// Raw-pointer field access predates `dangerous_implicit_autorefs`; the sites are reads and
// writes of `Copy` fields of a live record, and converting them to `addr_of!` is its own
// change (TOD-1202). Nothing here is a new allow: the lint did not exist when they landed.

use super::*;

impl Object {

    /// The half of the payload word that holds inline `slot`, the first the lower: one
    /// half-word access, which neither shifts nor touches the other slot.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn payload_half(slot: usize) -> usize {
        debug_assert!(slot < INLINE_PROPERTY_COUNT);
        if cfg!(target_endian = "little") {
            slot
        } else {
            INLINE_PROPERTY_COUNT - 1 - slot
        }
    }

    /// The narrow form at inline `slot` of the payload word, which holds the inline values.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn payload_narrow(&self, slot: usize) -> u32 {
        // SAFETY: `payload` is a `u64`, two in-bounds `u32` halves.
        unsafe {
            (&raw const self.payload)
                .cast::<u32>()
                .add(Self::payload_half(slot))
                .read()
        }
    }

    /// Stores the narrow form `narrow` at inline `slot` of the payload word, which holds the
    /// inline values.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn store_payload_narrow(&mut self, slot: usize, narrow: u32) {
        // SAFETY: `payload` is a `u64`, two in-bounds `u32` halves; `&mut self` is exclusive.
        unsafe {
            (&raw mut self.payload)
                .cast::<u32>()
                .add(Self::payload_half(slot))
                .write(narrow)
        };
    }

}
