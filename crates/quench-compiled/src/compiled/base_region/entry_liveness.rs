//! The backward flow of a region's entry reads (`numbers::entry_reads`) on the shared driver: each row's live input is
//! what its successors read, joined by union, and each row's own transfer is the one it is given.

use quench_runtime::bitset::BitSet;
use quench_runtime::dataflow::Dataflow;

/// The slots live into each row. Every row starts empty and sends its live inputs to its predecessors.
pub(super) struct ReadFlow<F> {
    pub(super) predecessors: Vec<Vec<usize>>,
    pub(super) capacity: usize,
    pub(super) transfer: F,
}

impl<F: Fn(usize, BitSet) -> BitSet> Dataflow for ReadFlow<F> {
    type State = BitSet;

    fn blocks(&self) -> usize {
        self.predecessors.len()
    }
    fn edges(&self, block: usize) -> &[usize] {
        &self.predecessors[block]
    }
    fn entry_state(&self, _: usize) -> Option<BitSet> {
        Some(BitSet::new(self.capacity))
    }
    fn join(&self, into: &mut BitSet, incoming: &BitSet) -> bool {
        into.union_with(incoming)
    }
    fn transfer(&mut self, block: usize, live: &BitSet) -> BitSet {
        (self.transfer)(block, live.clone())
    }
}
