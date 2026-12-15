//! What a sweep does beside freeing: checking its result, and which records its visit must show.

use super::RecordSpace;
#[cfg(debug_assertions)]
use std::sync::atomic::Ordering;

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// After a sweep every occupied record is marked or aged, never both: the invariant that
    /// lets a minor sweep skip the words no allocation reached and no aged record holds.
    #[cfg(debug_assertions)]
    pub(super) fn debug_assert_swept(&self) {
        for (block_index, block) in self.blocks.iter().enumerate() {
            for word_index in 0..block.occupied.len() {
                let (occupied, marked, aged) = (
                    block.occupied[word_index],
                    block.marked[word_index].load(Ordering::Relaxed),
                    block.aged[word_index],
                );
                assert_eq!(
                    occupied & !marked & !aged,
                    0,
                    "an unswept young record survives in block {block_index} word {word_index}"
                );
                assert_eq!(
                    aged & (marked | !occupied),
                    0,
                    "an aged record is marked or free after a sweep in block {block_index} word {word_index}"
                );
            }
        }
    }
}

/// Whether an object sweep must show its survivors: to list the owners of young runs, or to
/// rewrite property storage for a compaction. With neither, the visit reads every live
/// record for nothing.
#[inline]
pub(in crate::heap) fn objects_visited(
    young_runs: crate::value_vec::YoungRuns,
    compacts: bool,
) -> bool {
    compacts || young_runs.top != young_runs.floor
}
