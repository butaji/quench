//! The fact table a retirement clears: `FactStore` names its entries by tag, which a subject's
//! reader list holds (`SubjectReaders::facts`).

use std::ptr::NonNull;

/// The fact table's entries as a retirement sees them: 16-byte entries whose first word is
/// the tag, zero for an empty one (`vm::symbol_load_proof`). A retirement zeroes the tag of
/// each entry a subject's reader list names, so a later probe misses on its tag compare and
/// pays nothing for the retirement; an entry since reused for another fact is cleared as
/// well, which only costs that fact a walk.
#[derive(Clone, Copy)]
pub(crate) struct FactStore {
    entries: NonNull<[std::cell::Cell<u64>; 2]>,
    pub(super) count: u32,
}

impl FactStore {
    /// The store whose `count` entries start at `entries`, which stay mapped for as long as
    /// the heap does.
    #[inline]
    pub(crate) fn new(entries: NonNull<[std::cell::Cell<u64>; 2]>, count: u32) -> Self {
        Self { entries, count }
    }

    #[inline]
    pub(super) fn clear(self, entry: u32) {
        if entry < self.count {
            // SAFETY: `entry` is below the mapping's entry count (`new`).
            unsafe { (*self.entries.as_ptr().add(entry as usize))[0].set(0) };
        }
    }
}
