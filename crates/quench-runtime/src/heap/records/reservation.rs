//! A record space's address range: reserved on its first allocation, released with it.

use super::{HOLE_SPAN_FACTOR, OCCUPANCY_WORD_BITS, RECORDS_PER_BLOCK, RecordId, RecordSpace};
use super::storage::Storage;

pub(super) use crate::heap::budget::page_bytes;

/// Gives the pages of `[start, start + bytes)` back to the kernel (`MADV_DONTNEED`): they stay
/// mapped and read back as zero, and the next write faults them in again. Elsewhere it does
/// nothing, and the pages stay resident.
///
/// # Safety
/// `start` is page aligned, `bytes` is a multiple of the page size, and the range lies within a
/// mapping the budget made. It holds no live record: no reference into it may be used until a
/// record is written there again.
#[cfg(target_os = "linux")]
pub(in crate::heap) unsafe fn return_pages(start: *mut u8, bytes: usize) {
    // SAFETY: the caller's contract names whole pages of this space's mapping, none of them live.
    unsafe { libc::madvise(start.cast(), bytes, libc::MADV_DONTNEED) };
}

/// # Safety
/// As `return_pages` (on this platform the call does nothing).
#[cfg(not(target_os = "linux"))]
pub(in crate::heap) unsafe fn return_pages(_start: *mut u8, _bytes: usize) {}

/// The fewest records a space reserves where its whole range cannot be mapped: the prototype
/// link window (`staged::object_encoding::PROTO_RECORD_WINDOW`), which every space kept before
/// the spaces grew past it.
const MIN_RESERVED_RECORDS: usize = crate::staged::object_encoding::PROTO_RECORD_WINDOW;

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// Reserves its address range on the first call; `false` where that failed.
    pub(super) fn ensure_reserved(&mut self) -> bool {
        if self.blocks.records().is_some() {
            return true;
        }
        if self.reservation_failed {
            return false;
        }
        const { assert!(CAPACITY < u32::MAX as usize) };
        // The whole range where the address space allows it, else half of it, and so on down to
        // `MIN_RESERVED_RECORDS` (`MetadataBudget::reserve`). A space with a hole (`HOLE`) keeps
        // the ids past it, so it never maps less than them.
        let floor = CAPACITY.min(MIN_RESERVED_RECORDS.max(HOLE_SPAN_FACTOR * HOLE));
        let Some(blocks) = Storage::reserve(CAPACITY, floor) else {
            self.reservation_failed = true;
            return false;
        };
        self.blocks = blocks;
        true
    }
}

impl<T, const CAPACITY: usize, const HOLE: usize> Drop for RecordSpace<T, CAPACITY, HOLE> {
    fn drop(&mut self) {
        let Some(base) = self.blocks.records() else { return };
        // The cursor's unallocated run is occupied but uninitialized: its ids are not dropped.
        let cursor = self.cursor;
        for (block_index, block) in self.blocks.iter().enumerate() {
            for (word_index, word) in block.occupied.iter().copied().enumerate() {
                let mut live = word;
                while live != 0 {
                    let bit = live.trailing_zeros() as usize;
                    let id = (block_index * RECORDS_PER_BLOCK
                        + word_index * OCCUPANCY_WORD_BITS
                        + bit) as RecordId;
                    if (cursor.next..cursor.limit).contains(&id) {
                        live &= live - 1;
                        continue;
                    }
                    // SAFETY: every set bit outside the cursor's unallocated run denotes exactly one initialized record.
                    unsafe {
                        base
                            .as_ptr()
                            .add(id as usize)
                            .as_mut()
                            .unwrap()
                            .assume_init_drop()
                    };
                    live &= live - 1;
                }
            }
        }
        // The range is unmapped when `blocks` drops, after this body (`MetadataBudget`).
    }
}
