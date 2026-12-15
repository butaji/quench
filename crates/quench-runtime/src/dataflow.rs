//! The one fixpoint driver of the fact analyses: a worklist over basic blocks. A block's output
//! is joined into the input of each block it flows into, and a block runs again only when its
//! input grew. Forward analyses name their successors as `edges`, backward ones their
//! predecessors.

use crate::bitset::BitSet;
use std::collections::HashMap;
use std::hash::Hash;

/// The growths past which a node's value widens: the one limit every fixpoint widens at.
pub const WIDENING_ROUNDS: u32 = 6;

/// Whether the growth that takes a node to `count` growths widens: a growth past
/// `WIDENING_ROUNDS`. Each site says what widening does to its value; this says when.
pub const fn widens_at(count: u32) -> bool {
    count > WIDENING_ROUNDS
}

/// The growth counts of a fixpoint's nodes (blocks, cells, functions) under the one widening
/// policy: a node whose value keeps growing widens once its count is past `WIDENING_ROUNDS`.
pub struct Widening<K> {
    counts: HashMap<K, u32>,
}

impl<K> Default for Widening<K> {
    fn default() -> Self {
        Self {
            counts: HashMap::new(),
        }
    }
}

impl<K: Hash + Eq> Widening<K> {
    /// Counts one growth of `node`; true when that growth widens the node's value.
    pub fn visit(&mut self, node: K) -> bool {
        let count = self.counts.entry(node).or_default();
        *count += 1;
        widens_at(*count)
    }

    /// Whether the next growth of `node` widens, without counting it: what `visit` will say.
    pub fn widens_next(&self, node: &K) -> bool {
        widens_at(self.counts.get(node).copied().unwrap_or(0) + 1)
    }
}

/// A dataflow problem over `blocks()` basic blocks.
pub trait Dataflow {
    /// The state on entry to a block, or the output of one.
    type State: Clone + PartialEq;
    /// The number of blocks.
    fn blocks(&self) -> usize;
    /// The blocks a block's output flows into: its successors (forward) or predecessors (backward).
    /// `solve` reads a block's edges right after its `transfer`, so an analysis whose control
    /// depends on the state may name the edges its last `transfer` of the block took.
    fn edges(&self, block: usize) -> &[usize];
    /// The input a block starts with before any output reaches it, or `None` where nothing
    /// seeds it (it runs only once an output reaches it).
    fn entry_state(&self, block: usize) -> Option<Self::State>;
    /// Joins `incoming` into `into`; true when `into` changed.
    fn join(&self, into: &mut Self::State, incoming: &Self::State) -> bool;
    /// The output of `block` for the input `state`. May record per-instruction states.
    fn transfer(&mut self, block: usize, state: &Self::State) -> Self::State;
    /// The state `block` sends to its edge `target`, given its output `out`. Analyses that refine
    /// a state per edge (a branch's taken side) override this; the default passes `out` as is.
    fn transfer_edge(&self, _block: usize, _target: usize, out: &Self::State) -> Self::State {
        out.clone()
    }
    /// The state `block` sends along its `index`th edge, read right after its `transfer`. An
    /// analysis whose block reaches one target by several edges in different states (exception
    /// edges out of the middle of a block, recorded by `transfer`) overrides this; the default is
    /// `transfer_edge` to the edge's target.
    fn transfer_edge_at(&self, block: usize, index: usize, out: &Self::State) -> Self::State {
        self.transfer_edge(block, self.edges(block)[index], out)
    }
    /// Joins the state `block` sends along its `index`th edge, read right after its `transfer`, into
    /// `into`; true when `into` changed. The default joins `transfer_edge_at`'s copy; an analysis whose
    /// edge state is stored in its own rows joins those rows without the copy.
    fn join_edge_at(
        &self,
        block: usize,
        index: usize,
        out: &Self::State,
        into: &mut Self::State,
    ) -> bool {
        let edge = self.transfer_edge_at(block, index, out);
        self.join(into, &edge)
    }
    /// The input of `block` when the first output reaches it, from that output `incoming`. An
    /// analysis that adjusts a block's input whenever it joins (a contract it keeps, a widening it
    /// counts) adjusts the first one here; the default takes `incoming` as is.
    fn admit(&self, _block: usize, incoming: Self::State) -> Self::State {
        incoming
    }
}

/// Solves `analysis` to its fixpoint and returns each block's input state, `None` where no
/// seed or output reaches the block. The queue is a bitset, so
/// a block waits in it at most once.
pub fn solve<D: Dataflow>(analysis: &mut D) -> Vec<Option<D::State>> {
    solve_ordered::<D, false>(analysis)
}

/// `solve` of a backward problem: the same driver, its queue visiting blocks from the last to the
/// first, so a straight-line predecessor follows its successor. Block indices are unchanged.
pub fn solve_backward<D: Dataflow>(analysis: &mut D) -> Vec<Option<D::State>> {
    solve_ordered::<D, true>(analysis)
}

/// Reverse the queue indices for backward flows. This involution leaves state and edge
/// indices unchanged and visits straight-line predecessors after their successors.
fn solve_ordered<D: Dataflow, const BACKWARD: bool>(analysis: &mut D) -> Vec<Option<D::State>> {
    let count = analysis.blocks();
    let index_of = |i: usize| if BACKWARD { count - 1 - i } else { i };
    let mut states: Vec<Option<D::State>> = (0..count)
        .map(|block| analysis.entry_state(block))
        .collect();
    let mut work = BitSet::new(count);
    for (block, state) in states.iter().enumerate() {
        if state.is_some() {
            work.insert(index_of(block));
        }
    }
    propagate(work, |next, work| {
        let block = index_of(next);
        let Some(state) = states[block].as_ref() else { return };
        let out = analysis.transfer(block, state);
        for index in 0..analysis.edges(block).len() {
            let target = analysis.edges(block)[index];
            let changed = match &mut states[target] {
                Some(known) => analysis.join_edge_at(block, index, &out, known),
                slot => {
                    let edge = analysis.transfer_edge_at(block, index, &out);
                    *slot = Some(analysis.admit(target, edge));
                    true
                }
            };
            if changed {
                work.insert(index_of(target));
            }
        }
    });
    states
}

/// Process a changed point once until a transfer schedules it again. Coupled
/// forward/backward analyses can share this queue with the block solver.
pub(crate) fn propagate(mut work: BitSet, mut transfer: impl FnMut(usize, &mut BitSet)) {
    while let Some(point) = work.pop_first() {
        transfer(point, &mut work);
    }
}

/// Backward liveness. The caller provides only the local use/definition transfer.
/// Every block starts empty and sends its live inputs to its predecessors.
pub fn live_out(
    predecessors: Vec<Vec<usize>>,
    values: usize,
    transfer: impl Fn(usize, BitSet) -> BitSet,
) -> Vec<BitSet> {
    let mut flow = Liveness {
        predecessors,
        values,
        transfer,
    };
    solve_ordered::<_, true>(&mut flow)
        .into_iter()
        .map(|state| state.expect("every liveness block is seeded"))
        .collect()
}

struct Liveness<F> {
    predecessors: Vec<Vec<usize>>,
    values: usize,
    transfer: F,
}

impl<F: Fn(usize, BitSet) -> BitSet> Dataflow for Liveness<F> {
    type State = BitSet;

    fn blocks(&self) -> usize {
        self.predecessors.len()
    }
    fn edges(&self, block: usize) -> &[usize] {
        &self.predecessors[block]
    }
    fn entry_state(&self, _: usize) -> Option<BitSet> {
        Some(BitSet::new(self.values))
    }

    fn join(&self, into: &mut BitSet, incoming: &BitSet) -> bool {
        into.union_with(incoming)
    }

    fn join_edge_at(&self, _: usize, _: usize, out: &BitSet, into: &mut BitSet) -> bool {
        self.join(into, out)
    }

    fn transfer(&mut self, block: usize, live: &BitSet) -> BitSet {
        (self.transfer)(block, live.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backward_chain_visits_each_block_once() {
        let visits = std::cell::Cell::new(0);
        let result = live_out(vec![vec![], vec![0], vec![1]], 1, |block, mut set| {
            visits.set(visits.get() + 1);
            set.insert_growing(block * 65);
            set
        });
        assert_eq!(visits.get(), 3);
        assert_eq!(result[0].iter().collect::<Vec<_>>(), [65, 130]);
        assert!(result[2].iter().next().is_none());
    }

    #[test]
    fn backedges_revisit_only_until_membership_stabilizes() {
        let result = live_out(vec![vec![1], vec![0]], 2, |block, mut set| {
            set.insert(block);
            set
        });
        assert!(result.iter().all(|set| set.contains(0) && set.contains(1)));
    }
}
