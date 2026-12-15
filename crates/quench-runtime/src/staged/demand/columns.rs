//! The columns of `Wraps`: the registers a wrapping sum's destination can name, compressed where that saves matrix words.
use super::Point;
use crate::bitset::{BitSet, INLINE_WORDS, slot_bit, words_for};
use crate::bytecode::Register;
use smallvec::SmallVec;

/// Only a candidate destination can ever supply a wrapping definition.
/// Rank in the initial set is stable as counterexamples remove candidates.
/// Keep direct indices if compression would save no matrix words.
#[derive(Clone, Debug, Default)]
pub(super) struct Columns {
    pub(super) width: usize,
    groups: SmallVec<[(u64, usize); INLINE_WORDS]>,
}

impl Columns {
    pub(super) fn new(registers: usize, points: &[Point], wrapping: &BitSet) -> Self {
        let words = words_for(registers);
        let direct = Self {
            width: registers,
            groups: SmallVec::new(),
        };
        if words <= 1 {
            return direct;
        }
        let mut groups: SmallVec<[(u64, usize); INLINE_WORDS]> = smallvec::smallvec![(0_u64, 0); words];
        for pc in wrapping.iter() {
            let register = points[pc].definition.expect("candidate has a destination");
            let (word, bit) = slot_bit(usize::from(register));
            groups[word].0 |= bit;
        }
        let mut width = 0;
        for (mask, first) in &mut groups {
            *first = width;
            width += mask.count_ones() as usize;
        }
        if words_for(width) == words {
            direct
        } else {
            Self { width, groups }
        }
    }

    pub(super) fn index(&self, register: Register) -> Option<usize> {
        let index = usize::from(register);
        if self.groups.is_empty() {
            return (index < self.width).then_some(index);
        }
        let (word, bit) = slot_bit(index);
        let &(mask, first) = self.groups.get(word)?;
        (mask & bit != 0).then(|| first + (mask & (bit - 1)).count_ones() as usize)
    }
}
