//! Narrow words holding two narrow values each.

use super::*;

/// Narrow values packed into each word of a narrow run.
pub(crate) const NARROW_VALUES_PER_WORD: usize = 2;

/// The words a narrow run of `len` values fills.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) const fn narrow_words(len: usize) -> usize {
    len.div_ceil(NARROW_VALUES_PER_WORD)
}
/// The narrow value at `slot` of the narrow run whose first word is `words`.
///
/// # Safety
/// `words` addresses a narrow run holding `slot`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn narrow_slot(words: *const Value, slot: usize) -> u32 {
    let half = if cfg!(target_endian = "little") {
        slot % NARROW_VALUES_PER_WORD
    } else {
        NARROW_VALUES_PER_WORD - 1 - slot % NARROW_VALUES_PER_WORD
    };
    // SAFETY: the caller's run holds the word; a `Value` is a `u64`, two `u32` halves.
    unsafe {
        words
            .add(slot / NARROW_VALUES_PER_WORD)
            .cast::<u32>()
            .add(half)
            .read()
    }
}
