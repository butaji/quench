//! Mark bits and generational ages of a record space, read by the mark and minor phases.

use super::*;

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    #[inline(always)]
    pub(in crate::heap) fn mark(&mut self, id: RecordId) -> bool {
        let (block_index, record_index) = Self::split_id(id);
        self.blocks
            .get_mut(block_index)
            .is_some_and(|block| block.is_occupied(record_index) && block.mark(record_index))
    }

    /// Whether record `id` is aged: a newborn a minor collection under
    /// `PromotionAge::First` names (`age_newborns`), or a candidate counts unmarked
    /// (`rc_unmark`).
    #[inline(always)]
    pub(in crate::heap) fn is_aged(&self, id: RecordId) -> bool {
        let (block_index, record_index) = Self::split_id(id);
        self.blocks[block_index].aged[record_index / OCCUPANCY_WORD_BITS]
            & (1_u64 << (record_index % OCCUPANCY_WORD_BITS))
            != 0
    }

    pub(in crate::heap) fn is_marked(&self, id: RecordId) -> bool {
        let (block_index, record_index) = Self::split_id(id);
        self.blocks
            .get(block_index)
            .is_some_and(|block| block.is_occupied(record_index) && block.is_marked(record_index))
    }

    /// This space's records and mark words as the parallel full mark shares them
    /// (`ParallelRecordMarks`). The exclusive borrow is what lets workers set mark bits
    /// through it: nothing else reads or writes the space until the view's last use.
    pub(in crate::heap) fn parallel_marks(&mut self) -> ParallelRecordMarks<'_, T> {
        ParallelRecordMarks {
            blocks: self.blocks.as_mut_ptr(),
            block_count: self.blocks.len(),
            records: self.base.as_ptr().cast::<T>().cast_const(),
            _space: std::marker::PhantomData,
        }
    }

    #[cfg(debug_assertions)]
    pub(in crate::heap) fn snapshot_marks(&self) -> Vec<u64> {
        self.blocks
            .iter()
            .flat_map(|block| block.marked.iter().copied())
            .collect()
    }

    /// Visits every old (marked) record.
    #[cfg(debug_assertions)]
    pub(in crate::heap) fn for_each_marked(&self, mut visit: impl FnMut(RecordId)) {
        for (block_index, block) in self.blocks.iter().enumerate() {
            for (word_index, word) in block.marked.iter().copied().enumerate() {
                let mut marked = word;
                while marked != 0 {
                    let bit = marked.trailing_zeros() as usize;
                    let record_index = word_index * OCCUPANCY_WORD_BITS + bit;
                    visit((block_index * RECORDS_PER_BLOCK + record_index) as RecordId);
                    marked &= marked - 1;
                }
            }
        }
    }

    /// Every record becomes young: a full collection's starting state.
    pub(in crate::heap) fn clear_marks(&mut self) {
        for block in &mut self.blocks {
            block.marked.fill(0);
        }
        self.remembered.clear();
    }

    #[cfg(debug_assertions)]
    pub(in crate::heap) fn restore_marks(&mut self, marks: &[u64]) {
        let expected_len = self.blocks.len() * BLOCK_WORDS;
        assert_eq!(marks.len(), expected_len);
        for (block, block_marks) in self
            .blocks
            .iter_mut()
            .zip(marks.as_chunks::<BLOCK_WORDS>().0)
        {
            block.marked.copy_from_slice(block_marks);
        }
    }

    pub(in crate::heap) fn live_count(&self) -> usize {
        self.live
    }

    #[cfg(any(feature = "profile-aggregate", feature = "profile-memory"))]
    pub(in crate::heap) fn high_water(&self) -> usize {
        self.next_id as usize
    }

    /// The first id of each word young records can occupy: the free words loaded since the
    /// last sweep and the words of the fresh ids from `young_floor` up. A word may be listed
    /// twice (the free scan can reach the fresh ids' first word).
    pub(super) fn young_word_bases(
        young_words: &[RecordId],
        young_floor: RecordId,
        next_id: RecordId,
    ) -> impl Iterator<Item = RecordId> + '_ {
        let word_bits = OCCUPANCY_WORD_BITS as RecordId;
        let fresh_words = (young_floor / word_bits)..next_id.div_ceil(word_bits);
        young_words
            .iter()
            .copied()
            .chain(fresh_words.map(move |word| word * word_bits))
    }

    /// The block and in-block word index of the occupancy word starting at `base`.
    #[inline]
    pub(super) fn word_position(base: RecordId) -> (usize, usize) {
        let (block_index, record_index) = Self::split_id(base);
        (block_index, record_index / OCCUPANCY_WORD_BITS)
    }

    /// Names the records a minor collection under `age` finds newborn, before its mark sets
    /// their mark bits as it does the old records'. The barrier's `logged` records are old
    /// though unmarked, and are not newborn. Under `PromotionAge::Second` the sweep's words
    /// and their newborn records are listed (`minor_words`). Under `PromotionAge::First`
    /// every survivor becomes old, as an aged one does, so the newborn records are marked
    /// aged in place: the sweep then frees or promotes them alike, and shows its young
    /// survivors as the marked aged ones, with no list. Listing them cost acorn-wtb a
    /// quarter of a megabyte of max RSS, the capacity those lists kept.
    pub(in crate::heap) fn prepare_minor(&mut self, logged: &[RecordId], age: PromotionAge) {
        debug_assert!(self.minor_words.is_empty());
        // The newborns are named from occupancy: an unallocated run id is not one.
        self.retire_cursor();
        if !age.ages() {
            return self.age_newborns(logged);
        }
        let mut bases: Vec<RecordId> =
            Self::young_word_bases(&self.young_words, self.young_floor, self.next_id).collect();
        bases.append(&mut self.aged_words);
        bases.sort_unstable();
        bases.dedup();
        // The stopped mutator's log names old records whose barrier cleared their mark.
        // Restore those bits only while deriving newborn words: direct bit addressing
        // excludes each old record in O(1), without searching the sparse word list.
        // No observer runs until the bits are cleared again below.
        self.set_logged_marks(logged, true);
        self.minor_words.extend(bases.into_iter().map(|base| {
            let (block_index, word_index) = Self::word_position(base);
            let block = &self.blocks[block_index];
            (
                base,
                block.occupied[word_index] & !block.marked[word_index] & !block.aged[word_index],
            )
        }));
        self.set_logged_marks(logged, false);
    }

    /// `prepare_minor` under `PromotionAge::First`: every unmarked young record is marked aged
    /// in place, except the logged old ones.
    fn age_newborns(&mut self, logged: &[RecordId]) {
        for base in Self::young_word_bases(&self.young_words, self.young_floor, self.next_id) {
            let (block_index, word_index) = Self::word_position(base);
            let block = &mut self.blocks[block_index];
            block.aged[word_index] |= block.occupied[word_index] & !block.marked[word_index];
        }
        for &id in logged {
            let (block_index, word_index) = Self::word_position(id);
            self.blocks[block_index].aged[word_index] &=
                !(1_u64 << (id as usize % OCCUPANCY_WORD_BITS));
        }
    }

    /// Sets (`marked`) or clears each logged record's mark bit, which the barrier cleared.
    fn set_logged_marks(&mut self, logged: &[RecordId], marked: bool) {
        for &id in logged {
            let (block_index, word_index) = Self::word_position(id);
            let mask = 1_u64 << (id as usize % OCCUPANCY_WORD_BITS);
            let word = &mut self.blocks[block_index].marked[word_index];
            debug_assert!(
                !marked || *word & mask == 0,
                "the barrier unmarked each logged record"
            );
            if marked {
                *word |= mask
            } else {
                *word &= !mask
            }
        }
    }

    /// Every aged record becomes old, as a full collection leaves every survivor.
    pub(in crate::heap) fn forget_ages(&mut self) {
        for base in self.aged_words.drain(..) {
            let (block_index, word_index) = Self::word_position(base);
            self.blocks[block_index].aged[word_index] = 0;
        }
        self.minor_words.clear();
        self.promoted.clear();
    }
}
