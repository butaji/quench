//! A record space's address range: reserved on its first allocation, released with it.

use super::{HOLE_SPAN_FACTOR, OCCUPANCY_WORD_BITS, RECORDS_PER_BLOCK, RecordId, RecordSpace};
use crate::heap::budget::{MetadataBudget, PAGE_BYTES_FALLBACK, TableKind};
use std::mem::MaybeUninit;

pub(super) use crate::heap::budget::page_bytes;

/// Whether a record space has its address range: reserved on its first allocation, once;
/// a failed reservation is not retried.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reservation {
    Unreserved,
    Reserved,
    Failed,
}

/// Gives the pages of `[start, start + bytes)` back to the kernel (`MADV_DONTNEED`): they stay
/// mapped and read back as zero, and the next write faults them in again. Elsewhere it does
/// nothing, and the pages stay resident.
///
/// # Safety
/// `start` is page aligned, `bytes` is a multiple of the page size, and the range lies within a
/// mapping the budget made. It holds no live record: no reference into it may be used until a
/// record is written there again.
#[cfg(target_os = "linux")]
pub(super) unsafe fn return_pages(start: *mut u8, bytes: usize) {
    // SAFETY: the caller's contract names whole pages of this space's mapping, none of them live.
    unsafe { libc::madvise(start.cast(), bytes, libc::MADV_DONTNEED) };
}

/// # Safety
/// As `return_pages` (on this platform the call does nothing).
#[cfg(not(target_os = "linux"))]
pub(super) unsafe fn return_pages(_start: *mut u8, _bytes: usize) {}

/// The fewest records a space reserves where its whole range cannot be mapped: the prototype
/// link window (`staged::object_encoding::PROTO_RECORD_WINDOW`), which every space kept before
/// the spaces grew past it.
const MIN_RESERVED_RECORDS: usize = crate::staged::object_encoding::PROTO_RECORD_WINDOW;

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// Whether `base` names its address range.
    #[inline]
    pub(super) fn is_reserved(&self) -> bool {
        self.reservation == Reservation::Reserved
    }

    /// Reserves its address range on the first call; `false` where that failed.
    pub(super) fn ensure_reserved(&mut self) -> bool {
        match self.reservation {
            Reservation::Reserved => return true,
            Reservation::Failed => return false,
            Reservation::Unreserved => {}
        }
        // The mapping is page aligned, so it serves any record alignment up to a page.
        const { assert!(std::mem::align_of::<MaybeUninit<T>>() <= PAGE_BYTES_FALLBACK) };
        const { assert!(CAPACITY < u32::MAX as usize) };
        // The whole range where the address space allows it, else half of it, and so on down to
        // `MIN_RESERVED_RECORDS` (`MetadataBudget::reserve`). A space with a hole (`HOLE`) keeps
        // the ids past it, so it never maps less than them.
        let floor = CAPACITY.min(MIN_RESERVED_RECORDS.max(HOLE_SPAN_FACTOR * HOLE));
        let Some(range) =
            MetadataBudget::reserve::<MaybeUninit<T>>(TableKind::RecordSpace, CAPACITY, floor)
        else {
            self.reservation = Reservation::Failed;
            return false;
        };
        self.base = range.base();
        self.reserved = range.capacity();
        self.reservation = Reservation::Reserved;
        // The block metadata never moves either: room for every block the range can hold
        // is taken now, as address space only, and a block's pages are touched when it is
        // made. A pointer into it (`native_mark_blocks`) stays valid for the space's life.
        self.blocks
            .reserve_exact(self.reserved.div_ceil(RECORDS_PER_BLOCK));
        self.range = Some(range);
        true
    }
}

impl<T, const CAPACITY: usize, const HOLE: usize> Drop for RecordSpace<T, CAPACITY, HOLE> {
    fn drop(&mut self) {
        if !self.is_reserved() {
            return;
        }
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
                        self.base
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
        // The range is unmapped when `range` drops, after this body (`MetadataBudget`).
    }
}
