//! The one fixpoint driver of the fact analyses: a worklist over basic blocks. A block's output
//! is joined into the input of each block it flows into, and a block runs again only when its
//! input grew. Forward analyses name their successors as `edges`, backward ones their
//! predecessors.

use crate::bitset::BitSet;

pub use quench_rows::spec::{WIDENING_ROUNDS, Widening, widens_at};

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

/// Sets `into` to `joined`, the join of its old value with an incoming one; true when `into` changed.
pub fn set_joined<S: PartialEq>(into: &mut S, joined: S) -> bool {
    let changed = joined != *into;
    *into = joined;
    changed
}

/// Solves `analysis` to its fixpoint and returns each block's input state, `None` where no
/// seed or output reaches the block. The queue is a bitset, so
/// a block waits in it at most once.
pub fn solve<D: Dataflow>(analysis: &mut D) -> Vec<Option<D::State>> {
    solve_ordered::<D, false, _>(analysis, D::entry_state, Option::as_mut)
}

/// `solve` of a backward problem: the same driver, its queue visiting blocks from the last to the
/// first, so a straight-line predecessor follows its successor. Block indices are unchanged.
pub fn solve_backward<D: Dataflow>(analysis: &mut D) -> Vec<Option<D::State>> {
    solve_ordered::<D, true, _>(analysis, D::entry_state, Option::as_mut)
}

/// Reverse the queue indices for backward flows. This involution leaves state and edge
/// indices unchanged and visits straight-line predecessors after their successors.
/// A sparse analysis stores optional inputs and admits each first edge. A
/// fully seeded fold stores the lattice itself, so every edge joins directly.
/// The same projection reads a queued input and updates a destination.
pub(crate) fn solve_ordered<D: Dataflow, const BACKWARD: bool, S: From<D::State>>(
    analysis: &mut D,
    seed: impl Fn(&D, usize) -> S,
    project: impl Fn(&mut S) -> Option<&mut D::State>,
) -> Vec<S> {
    let count = analysis.blocks();
    let index_of = |i: usize| if BACKWARD { count - 1 - i } else { i };
    let mut states: Vec<S> = (0..count).map(|block| seed(analysis, block)).collect();
    let work = BitSet::from_fn(count, |i| project(&mut states[index_of(i)]).is_some());
    propagate(work, |next, work| {
        let block = index_of(next);
        let Some(state) = project(&mut states[block]) else { return };
        let out = analysis.transfer(block, state);
        for index in 0..analysis.edges(block).len() {
            let target = analysis.edges(block)[index];
            let changed = match project(&mut states[target]) {
                Some(known) => analysis.join_edge_at(block, index, &out, known),
                None => {
                    let edge = analysis.transfer_edge_at(block, index, &out);
                    states[target] = analysis.admit(target, edge).into();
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
