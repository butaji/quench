//! The record marks a parallel full mark sets atomically, through the serial mark's own words.

use super::*;
use super::marks::{marked_in, mark_in};

/// One record space during a parallel full mark: its blocks, whose occupancy is read-only
/// and whose mark words are atomic, and the records themselves. These are the words the
/// serial mark sets with `mark_if_new`: both call `mark_in`. Workers read records and set
/// bits, nothing else: no record is inserted, removed or written, and no block is added,
/// until the marking scope joins (the stopped-mutator invariant of
/// `parallel_mark::ParallelMarkView`).
pub(in crate::heap) struct ParallelRecordMarks<'space, T> {
    pub(super) blocks: &'space [RecordBlock],
    pub(super) records: *const T,
    pub(super) _space: std::marker::PhantomData<&'space [T]>,
}

impl<T> Clone for ParallelRecordMarks<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for ParallelRecordMarks<'_, T> {}

impl<'space, T> ParallelRecordMarks<'space, T> {
    /// Marks record `id` when it is occupied and unmarked: `true` for the one caller that set it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn mark_if_new(&self, id: RecordId) -> bool {
        mark_in(self.blocks, id)
    }

    /// Whether record `id` is occupied and marked.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn is_marked(&self, id: RecordId) -> bool {
        marked_in(self.blocks, id)
    }

    /// Brings in record `id` for the visit that follows (`crate::prefetch::read`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn prefetch_record(&self, id: RecordId) {
        crate::prefetch::read(self.records.wrapping_add(id as usize));
    }

    /// Whether record `id` is occupied.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn occupied(&self, id: RecordId) -> bool {
        let (block_index, record_index) = (
            id as usize / RECORDS_PER_BLOCK,
            id as usize % RECORDS_PER_BLOCK,
        );
        self.blocks
            .get(block_index)
            .is_some_and(|block| block.is_occupied(record_index))
    }

    /// The record `id`.
    ///
    /// # Safety
    /// `mark_if_new(id)` must have answered `true` (or the record be otherwise known to be
    /// occupied) through this view.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) unsafe fn get(&self, id: RecordId) -> &'space T {
        // SAFETY: an occupied id names an initialized record, which no one writes or frees
        // while the view lives.
        unsafe { &*self.records.add(id as usize) }
    }
}
