//! The layout of an arena's mapping: the blocks, then the tables that describe them.
//!
//! Every table is indexed by the block's start in smallest-class slots, so one offset names one
//! entry in each. The accessors return raw pointers; the arena reads and writes them under its
//! lock.

use std::ffi::c_void;
use std::mem::size_of;

use super::{FLAG_BYTES, LIST_BYTES, MIN_SHIFT, SLOT_BYTES, WORD_BITS};

/// Where an arena's mapping lies: `reserved` bytes of blocks, then the tables below.
#[derive(Clone, Copy)]
pub(super) struct Map {
    pub(super) base: usize,
    pub(super) reserved: usize,
}

impl Map {
    /// Slots in the tables: one per smallest-class offset.
    pub(super) fn slots(self) -> usize {
        self.reserved >> MIN_SHIFT
    }

    /// Words of one class's bitmap, which has a bit for each smallest-class offset.
    pub(super) fn words_per_class(self) -> usize {
        self.slots().div_ceil(WORD_BITS)
    }

    /// The request slots start after the blocks; the pending list, the flags and the bitmaps
    /// follow them in that order.
    pub(super) fn requests(self) -> usize {
        self.base + self.reserved
    }

    pub(super) fn pending_list(self) -> usize {
        self.requests() + self.slots() * SLOT_BYTES
    }

    pub(super) fn pending_flags(self) -> usize {
        self.pending_list() + self.slots() * LIST_BYTES
    }

    pub(super) fn bitmaps(self) -> usize {
        self.pending_flags() + self.slots() * FLAG_BYTES
    }

    /// The request slot of the block that starts at `offset`.
    pub(super) fn request(self, offset: usize) -> *mut u32 {
        (self.requests() + (offset >> MIN_SHIFT) * SLOT_BYTES) as *mut u32
    }

    /// Entry `index` of the pending list.
    pub(super) fn pending_entry(self, index: usize) -> *mut u32 {
        (self.pending_list() + index * LIST_BYTES) as *mut u32
    }

    /// The flags of `slot`.
    pub(super) fn flags(self, slot: usize) -> *mut u8 {
        (self.pending_flags() + slot * FLAG_BYTES) as *mut u8
    }

    /// Word `word` of class `class`'s free bitmap.
    pub(super) fn word(self, class: usize, word: usize) -> *mut u64 {
        (self.bitmaps() + (class * self.words_per_class() + word) * size_of::<u64>()) as *mut u64
    }

    /// The word and mask of the free bit of the block that starts at `offset` in class `class`.
    pub(super) fn free_bit(self, class: usize, offset: usize) -> (*mut u64, u64) {
        let index = offset >> (class as u32 + MIN_SHIFT);
        (self.word(class, index / WORD_BITS), 1 << (index % WORD_BITS))
    }

    /// Takes the pending-list entry at `index`: the slot it names, and the flags it carried, which
    /// are cleared.
    ///
    /// # Safety
    /// The lock is held, and `index` is below the pending length.
    pub(super) unsafe fn take_pending(self, index: usize) -> (usize, u8) {
        // SAFETY: the entry is in the list, as the caller holds the lock and `index` is listed.
        let slot = unsafe { *self.pending_entry(index) } as usize;
        // SAFETY: the flags of a listed slot are in the table.
        (slot, unsafe { std::mem::take(&mut *self.flags(slot)) })
    }

    /// Returns the `bytes` at `offset` to the kernel.
    ///
    /// # Safety
    /// The range holds nothing in use.
    pub(super) unsafe fn return_pages(self, offset: usize, bytes: usize) {
        // SAFETY: the range lies in the mapping and holds nothing in use, as the caller ensures.
        unsafe {
            libc::madvise(
                (self.base + offset) as *mut c_void,
                bytes,
                libc::MADV_DONTNEED,
            )
        };
    }
}
