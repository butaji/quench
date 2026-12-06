//! The record marks a parallel full mark sets atomically, through the serial mark's own words.

use super::*;
use std::sync::atomic::AtomicU64;

/// The parallel mark sets a record's bit in its block's `marked` word through an atomic view
/// of that same word, so both must share one layout.
const _: () = assert!(
    size_of::<AtomicU64>() == size_of::<u64>() && align_of::<AtomicU64>() == align_of::<u64>()
);

/// One record space during a parallel full mark: its occupancy words, read-only, and its
/// mark words, set atomically. These are the words the serial mark sets with `mark`; only
/// the access differs. Workers read records and set bits, nothing else: no record is
/// inserted, removed or written, and no block is added, until the marking scope joins
/// (the stopped-mutator invariant of `parallel_mark::ParallelMarkView`).
pub(in crate::heap) struct ParallelRecordMarks<'space, T> {
    pub(super) blocks: *mut RecordBlock,
    pub(super) block_count: usize,
    pub(super) records: *const T,
    pub(super) _space: std::marker::PhantomData<&'space mut [T]>,
}

impl<T> Clone for ParallelRecordMarks<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for ParallelRecordMarks<'_, T> {}

impl<'space, T> ParallelRecordMarks<'space, T> {
    /// Sets record `id`'s mark bit when the record is occupied and the bit is clear: `true`
    /// for the one caller that set it, as `RecordSpace::mark` answers serially.
    #[inline(always)]
    pub(in crate::heap) fn mark_if_new(&self, id: RecordId) -> bool {
        let (block_index, record_index) = (
            id as usize / RECORDS_PER_BLOCK,
            id as usize % RECORDS_PER_BLOCK,
        );
        if block_index >= self.block_count {
            return false;
        }
        let word_index = record_index / OCCUPANCY_WORD_BITS;
        let mask = 1_u64 << (record_index % OCCUPANCY_WORD_BITS);
        // SAFETY: the block is in bounds, and no occupancy word is written while marking.
        let occupied = unsafe {
            let block = self.blocks.add(block_index);
            std::ptr::addr_of!((*block).occupied)
                .cast::<u64>()
                .add(word_index)
                .read()
        };
        if occupied & mask == 0 {
            return false;
        }
        // SAFETY: the word is in bounds and aligned for an atomic (the layout assertion), and
        // while the view lives every access to mark words goes through atomics.
        let word = unsafe {
            let block = self.blocks.add(block_index);
            AtomicU64::from_ptr(
                std::ptr::addr_of_mut!((*block).marked)
                    .cast::<u64>()
                    .add(word_index),
            )
        };
        super::super::mark_word_if_new(word, mask)
    }

    /// Whether record `id` is occupied.
    #[inline(always)]
    pub(in crate::heap) fn occupied(&self, id: RecordId) -> bool {
        let (block_index, record_index) = (
            id as usize / RECORDS_PER_BLOCK,
            id as usize % RECORDS_PER_BLOCK,
        );
        // SAFETY: the block is in bounds, and no occupancy word is written while marking.
        block_index < self.block_count
            && unsafe {
                let block = self.blocks.add(block_index);
                std::ptr::addr_of!((*block).occupied)
                    .cast::<u64>()
                    .add(record_index / OCCUPANCY_WORD_BITS)
                    .read()
            } & (1_u64 << (record_index % OCCUPANCY_WORD_BITS))
                != 0
    }

    /// The record `id`.
    ///
    /// # Safety
    /// `mark_if_new(id)` must have answered `true` (or the record be otherwise known to be
    /// occupied) through this view.
    #[inline(always)]
    pub(in crate::heap) unsafe fn get(&self, id: RecordId) -> &'space T {
        // SAFETY: an occupied id names an initialized record, which no one writes or frees
        // while the view lives.
        unsafe { &*self.records.add(id as usize) }
    }
}
