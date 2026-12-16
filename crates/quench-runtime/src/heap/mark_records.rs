//! The serial mark's visit of the rarer record kinds, and the mark-bit helpers.

use super::*;

impl Heap {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn marked(marks: &[AtomicU64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        marks[word].load(Ordering::Relaxed) & mask != 0
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn mark_serial(marks: &[AtomicU64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        mark_word_if_new(&marks[word], mask)
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn marked_words(marks: &[u64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        marks[word] & mask != 0
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn snapshot_marks(marks: &[AtomicU64]) -> Vec<u64> {
        marks
            .iter()
            .map(|word| word.load(Ordering::Relaxed))
            .collect()
    }
    #[inline]
    pub(super) fn clear_marks(marks: &[AtomicU64]) {
        for word in marks {
            word.store(0, Ordering::Relaxed);
        }
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn restore_marks(marks: &[AtomicU64], words: &[u64]) {
        debug_assert_eq!(marks.len(), words.len());
        for (mark, value) in marks.iter().zip(words) {
            mark.store(*value, Ordering::Relaxed);
        }
    }
}
