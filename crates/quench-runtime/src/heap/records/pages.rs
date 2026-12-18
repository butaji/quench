//! Iteration over live records, withheld ids, and returning the pages of empty blocks.

use super::reservation::{page_bytes, return_pages};
use super::*;

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    pub(in crate::heap) fn for_each_live(&self, mut visit: impl FnMut(RecordId, &T)) {
        let cursor = self.cursor;
        for (block_index, block) in self.blocks.iter().enumerate() {
            for (word_index, word) in block.occupied.iter().copied().enumerate() {
                let mut live = word;
                while live != 0 {
                    let bit = live.trailing_zeros() as usize;
                    let record_index = word_index * OCCUPANCY_WORD_BITS + bit;
                    let id = (block_index * RECORDS_PER_BLOCK + record_index) as RecordId;
                    if !Self::in_unallocated_run(cursor, id) {
                        // SAFETY: every occupied bit outside the cursor's unallocated run names an initialized record.
                        visit(id, unsafe {
                            (*self.base().add(id as usize)).assume_init_ref()
                        });
                    }
                    live &= live - 1;
                }
            }
        }
    }

    pub(in crate::heap) fn for_each_live_mut(&mut self, mut visit: impl FnMut(RecordId, &mut T)) {
        let base = self.base();
        let cursor = self.cursor;
        for (block_index, block) in self.blocks.iter().enumerate() {
            for (word_index, word) in block.occupied.iter().copied().enumerate() {
                let mut live = word;
                while live != 0 {
                    let bit = live.trailing_zeros() as usize;
                    let record_index = word_index * OCCUPANCY_WORD_BITS + bit;
                    let id = (block_index * RECORDS_PER_BLOCK + record_index) as RecordId;
                    if !Self::in_unallocated_run(cursor, id) {
                        // SAFETY: each occupied ID is visited once and `&mut self`
                        // excludes every other reference into this space.
                        visit(id, unsafe {
                            (*base.add(id as usize)).assume_init_mut()
                        });
                    }
                    live &= live - 1;
                }
            }
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn is_occupied(&self, id: RecordId) -> bool {
        let (block_index, record_index) = Self::split_id(id);
        self.blocks
            .get(block_index)
            .is_some_and(|block| block.is_occupied(record_index))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn is_live(&self, id: RecordId) -> bool {
        id < self.next_id && self.is_occupied(id)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn split_id(id: RecordId) -> (usize, usize) {
        let id = id as usize;
        (id / RECORDS_PER_BLOCK, id % RECORDS_PER_BLOCK)
    }

    pub(super) fn highest_free_before(&self, mut end: RecordId) -> Option<RecordId> {
        while end != 0 {
            let candidate = end - 1;
            let (block_index, record_index) = Self::split_id(candidate);
            let word_index = record_index / OCCUPANCY_WORD_BITS;
            let bit_count = record_index % OCCUPANCY_WORD_BITS + 1;
            let valid_bits = u64::MAX >> (OCCUPANCY_WORD_BITS - bit_count);
            let block = self
                .blocks
                .get(block_index)
                .expect("every allocated ID belongs to an initialized record block");
            let free_bits = !(block.occupied[word_index] | block.withheld[word_index]) & valid_bits;
            if free_bits != 0 {
                let bit = OCCUPANCY_WORD_BITS - 1 - free_bits.leading_zeros() as usize;
                return Some(
                    (block_index * RECORDS_PER_BLOCK + word_index * OCCUPANCY_WORD_BITS + bit)
                        as RecordId,
                );
            }
            end = (block_index * RECORDS_PER_BLOCK + word_index * OCCUPANCY_WORD_BITS) as RecordId;
        }
        None
    }

    /// The bytes this space holds committed: every block's metadata, and the records of the
    /// blocks whose pages are still resident (`dirty`). `return_free_pages` gives a block's
    /// pages back and clears its `dirty` bit, so the ledger falls with them: the block count
    /// is a high-water mark that a full collection never lowers.
    pub(in crate::heap) fn allocated_bytes(&self) -> usize {
        let resident_blocks = self.dirty.iter().count();
        self.blocks.len() * size_of::<RecordBlock>()
            + resident_blocks * RECORDS_PER_BLOCK * size_of::<T>()
    }

    /// Keeps the freed `id` from reuse until `release_withheld`, so a Value naming the
    /// record it held names no other record meanwhile; how many ids are withheld.
    pub(in crate::heap) fn withhold(&mut self, id: RecordId) -> usize {
        let (block_index, record_index) = Self::split_id(id);
        let Some(block) = self.blocks.get_mut(block_index) else {
            return self.withheld;
        };
        debug_assert!(
            !block.is_occupied(record_index),
            "only a freed id is withheld"
        );
        let word_index = record_index / OCCUPANCY_WORD_BITS;
        let mask = 1_u64 << (record_index % OCCUPANCY_WORD_BITS);
        if block.withheld[word_index] & mask == 0 {
            block.withheld[word_index] |= mask;
            self.withheld += 1;
        }
        self.withheld
    }

    /// Makes every withheld id reusable again, scanning down from the high water.
    pub(in crate::heap) fn release_withheld(&mut self) {
        if self.withheld == 0 {
            return;
        }
        for (block_index, block) in self.blocks.iter_mut().enumerate() {
            let hole = Self::in_hole((block_index * RECORDS_PER_BLOCK) as RecordId);
            block.withheld = [if hole { u64::MAX } else { 0 }; BLOCK_WORDS];
        }
        self.withheld = 0;
        self.free_cursor = self.next_id;
        self.free_word = 0;
    }

    /// After a full collection's sweep: gives the pages of the empty record blocks back to the
    /// kernel, and lowers the high water mark past the empty top blocks, so allocation reuses the
    /// low ids first. Returns the bytes returned.
    ///
    /// The block metadata stays where it is (`blocks` never shrinks, and `free_word_occupied`
    /// and the native mark pointers name it); only the pages of the records move. A block is
    /// returned when it is `returnable`, and the `RESERVE_MIN_BLOCKS` (or a quarter of the live
    /// blocks, if more) nearest the high water mark on each side stay resident: the ids that
    /// allocation reaches first. The high water mark falls to the end of the last block holding
    /// an occupied or withheld id; a cursor run is occupied, so no returned page holds one.
    ///
    /// A returned page reads back as zero. That is no record: a record is read only where its
    /// occupancy bit is set, and the sweep, the marks and the drop all read occupancy first.
    pub(in crate::heap) fn return_free_pages(&mut self) -> usize {
        if self.blocks.records().is_none() || self.cursor.next < self.cursor.limit || self.free_word != 0 {
            return 0;
        }
        let end_block = self
            .blocks
            .iter()
            .rposition(RecordBlock::in_use)
            .map_or(0, |index| index + 1);
        let lowered = (end_block * RECORDS_PER_BLOCK).min(self.next_id as usize) as RecordId;
        self.next_id = lowered;
        // The sweep set `young_floor` to the old high water mark; the ids between are free now.
        self.young_floor = lowered;
        let pivot = self.next_id as usize / RECORDS_PER_BLOCK;
        let released = self.releasable_blocks(pivot);
        let returned = self.return_block_runs(&released);
        self.free_cursor = if self.live < self.next_id as usize {
            self.next_id
        } else {
            0
        };
        returned
    }

    /// Minimum contiguous byte length for returning interior empty record blocks below `pivot`;
    /// smaller fragmented holes stay warm for `free_cursor` reuse instead of thrashing `madvise`.
    const INTERIOR_RETURN_MIN_BYTES: usize = 64 << 10;

    /// The blocks `return_free_pages` releases, in order: the returnable tail blocks past the
    /// reserve and the contiguous interior runs of at least `INTERIOR_RETURN_MIN_BYTES` past
    /// the interior reserve nearest `pivot`.
    fn releasable_blocks(&mut self, pivot: usize) -> Vec<usize> {
        let reserve =
            (self.live.div_ceil(RECORDS_PER_BLOCK) / RESERVE_SHARE_DIVISOR).max(RESERVE_MIN_BLOCKS);
        let mut released = Vec::new();
        self.collect_interior_releasable(pivot, reserve, &mut released);
        self.collect_tail_releasable(pivot, reserve, &mut released);
        debug_assert!(released.windows(2).all(|pair| pair[0] < pair[1]));
        released
    }

    fn collect_interior_releasable(
        &mut self,
        pivot: usize,
        reserve: usize,
        released: &mut Vec<usize>,
    ) {
        let mut kept = 0;
        let mut candidates = Vec::new();
        for index in (0..pivot.min(self.blocks.len())).rev() {
            if self.returnable(index) {
                if kept < reserve {
                    kept += 1;
                } else {
                    candidates.push(index);
                }
            }
        }
        candidates.reverse();
        let block_bytes = RECORDS_PER_BLOCK * size_of::<MaybeUninit<T>>();
        for run in candidates.chunk_by(|&first, &next| first + 1 == next) {
            if run.len().saturating_mul(block_bytes) >= Self::INTERIOR_RETURN_MIN_BYTES {
                for &index in run {
                    self.dirty.remove(index);
                }
                released.extend_from_slice(run);
            }
        }
    }

    fn collect_tail_releasable(
        &mut self,
        pivot: usize,
        reserve: usize,
        released: &mut Vec<usize>,
    ) {
        let mut kept = 0;
        for index in pivot..self.blocks.len() {
            if self.returnable(index) {
                if kept < reserve {
                    kept += 1;
                } else {
                    self.dirty.remove(index);
                    released.push(index);
                }
            }
        }
    }

    /// Returns the pages of the released blocks, `released` sorted; returns the bytes returned.
    fn return_block_runs(&self, released: &[usize]) -> usize {
        let block_bytes = RECORDS_PER_BLOCK * size_of::<MaybeUninit<T>>();
        let mapped_bytes = self.capacity() * size_of::<MaybeUninit<T>>();
        let page = page_bytes();
        let mut returned = 0;
        // Adjacent blocks form one run, returned by one call: whole pages inside the run, so a
        // page that also holds a block not returned stays resident.
        for run in released.chunk_by(|&first, &next| first + 1 == next) {
            let start = (run[0] * block_bytes).next_multiple_of(page);
            let end = ((run[run.len() - 1] + 1) * block_bytes).min(mapped_bytes);
            let end = end - end % page;
            if end > start {
                // SAFETY: `start` and the length are whole pages inside this space's mapping,
                // and the blocks named hold no occupied or withheld id, so no live record.
                unsafe { return_pages(self.base().cast::<u8>().add(start), end - start) };
                returned += end - start;
            }
        }
        returned
    }

    pub(in crate::heap) fn reusable_ids(&self) -> usize {
        self.next_id as usize - self.live
    }

    pub(in crate::heap) fn allocation_scan_cursor(&self) -> usize {
        self.free_cursor as usize
    }
}
