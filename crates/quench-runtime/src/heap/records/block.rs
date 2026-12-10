//! The occupancy and mark bits of one record block (`RecordBlock`).

use super::*;

impl RecordBlock {
    #[inline]
    pub(super) fn new() -> Self {
        Self {
            occupied: [0; BLOCK_WORDS],
            withheld: [0; BLOCK_WORDS],
            marked: [0; BLOCK_WORDS],
            aged: [0; BLOCK_WORDS],
        }
    }

    /// Whether any id of this block is occupied or withheld.
    #[inline]
    pub(super) fn in_use(&self) -> bool {
        self.occupied
            .iter()
            .chain(self.withheld.iter())
            .any(|&word| word != 0)
    }

    #[inline(always)]
    pub(super) fn claim(&mut self, index: usize) -> bool {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        let mask = 1_u64 << bit;
        let word = &mut self.occupied[word_index];
        if *word & mask != 0 {
            return false;
        }
        *word |= mask;
        true
    }

    #[inline(always)]
    pub(super) fn is_occupied(&self, index: usize) -> bool {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        self.occupied[word_index] & (1_u64 << bit) != 0
    }

    /// The occupancy bits of record indices `from..to` of this block, word by word: the masks
    /// of one occupancy word at a time. `set` occupies them (none may be occupied yet), else frees them.
    pub(super) fn set_occupancy_range(&mut self, from: usize, to: usize, set: bool) {
        let mut index = from;
        while index < to {
            let word_index = index / OCCUPANCY_WORD_BITS;
            let word_end = ((word_index + 1) * OCCUPANCY_WORD_BITS).min(to);
            let span = word_end - index;
            let mask = (u64::MAX >> (OCCUPANCY_WORD_BITS - span)) << (index % OCCUPANCY_WORD_BITS);
            let word = &mut self.occupied[word_index];
            if set {
                debug_assert_eq!(*word & mask, 0, "a cursor run's ids are unoccupied");
                *word |= mask;
            } else {
                *word &= !mask;
            }
            index = word_end;
        }
    }

    #[cfg(test)]
    pub(super) fn release(&mut self, index: usize) {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        debug_assert!(self.is_occupied(index));
        self.occupied[word_index] &= !(1_u64 << bit);
    }

    #[inline(always)]
    pub(super) fn mark(&mut self, index: usize) -> bool {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        let mask = 1_u64 << bit;
        if self.marked[word_index] & mask != 0 {
            return false;
        }
        debug_assert!(self.occupied[word_index] & mask != 0);
        self.marked[word_index] |= mask;
        true
    }

    #[inline]
    pub(super) fn is_marked(&self, index: usize) -> bool {
        let word_index = index / OCCUPANCY_WORD_BITS;
        let bit = index % OCCUPANCY_WORD_BITS;
        self.marked[word_index] & (1_u64 << bit) != 0
    }
}
