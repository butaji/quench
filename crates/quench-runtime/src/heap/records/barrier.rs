//! The write barrier and the remembered log: the records a write logs for the next minor sweep.

use super::*;

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// The write barrier for a write into record `id`: the generational log (`remember`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn barrier(&mut self, id: RecordId) {
        self.remember(id);
    }

    /// Mutable access that writes no reference into the record (the collector's own
    /// compaction and remapping). It does not pass the write barrier.
    ///
    /// # Safety
    /// `id` must come from a live direct Value of this record family, and
    /// the caller must have exclusive access to the heap.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) unsafe fn get_live_mut_unbarriered(&mut self, id: RecordId) -> &mut T {
        debug_assert!(
            self.is_occupied(id),
            "live slot names an initialized record"
        );
        // SAFETY: guaranteed by the caller's live-slot and exclusive-access invariants.
        unsafe { (*self.base().add(id as usize)).assume_init_mut() }
    }

    /// Whether storing `stored` into record `id` logs it (`remember`): a reference into a
    /// record the last collection left marked and no store has logged since. Any other
    /// store passes the barrier without effect.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn store_logs(&self, id: RecordId, stored: Value) -> bool {
        stored.heap_index().is_some() && self.store_logs_reference(id)
    }

    /// `store_logs` of a store whose value is a heap reference, by the value's proof: only the
    /// record's mark bit is asked (`Proven<SlotClass>` with `may_reference`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn store_logs_reference(&self, id: RecordId) -> bool {
        self.barrier_marked(id)
    }

    /// Whether record `id` is marked (left marked by the last collection and not yet logged): the
    /// staged mark-bit row (`staged::barrier::mark_bit`) over this space's block table.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn barrier_marked(&self, id: RecordId) -> bool {
        // A live id belongs to an initialized block, so the staged bit test reads within the table.
        let mut stage = crate::staged::Concrete::new();
        crate::staged::barrier::mark_bit(&mut stage, self.blocks.as_ptr() as u64, u64::from(id))
            != 0
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn remember(&mut self, id: RecordId) {
        if self.barrier_marked(id) {
            self.unmark_and_log(id);
        }
    }

    /// Clears the mark of record `id` (set by the caller's `barrier_marked` test) and logs it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn unmark_and_log(&mut self, id: RecordId) {
        let (block_index, record_index) = Self::split_id(id);
        // SAFETY: a live id belongs to an initialized block.
        let block = unsafe { self.blocks.get_unchecked_mut(block_index) };
        *block.marked[record_index / OCCUPANCY_WORD_BITS].get_mut() &=
            !(1_u64 << (record_index % OCCUPANCY_WORD_BITS));
        self.log_remembered(id);
    }

    /// Logs a record the barrier just unmarked, out of line: the log grows only once per
    /// record per collection, so the stores that pass the barrier keep no call in their path.
    #[cold]
    #[inline(never)]
    fn log_remembered(&mut self, id: RecordId) {
        self.logs.get_or_insert_default().remembered.push(id);
    }

    /// The records the barrier logged since the last collection; each is unmarked.
    pub(in crate::heap) fn take_remembered(&mut self) -> Vec<RecordId> {
        self.logs.as_mut().map(|logs| std::mem::take(&mut logs.remembered)).unwrap_or_default()
    }

    #[cfg(test)]
    pub(in crate::heap) fn remembered_count(&self) -> usize {
        self.logs.as_ref().map_or(0, |logs| logs.remembered.len())
    }

    #[cfg(test)]
    pub(in crate::heap) fn remove_live(&mut self, id: RecordId) -> T {
        debug_assert!(self.is_occupied(id), "sweep removes an initialized record");
        let (block_index, record_index) = Self::split_id(id);
        self.blocks[block_index].release(record_index);
        *self.blocks[block_index].marked[record_index / OCCUPANCY_WORD_BITS].get_mut() &=
            !(1_u64 << (record_index % OCCUPANCY_WORD_BITS));
        self.free_cursor = self.next_id;
        self.free_word = 0;
        self.live -= 1;
        // SAFETY: release cleared the bit and this id was initialized exactly once.
        unsafe { self.base().add(id as usize).read().assume_init() }
    }
}
