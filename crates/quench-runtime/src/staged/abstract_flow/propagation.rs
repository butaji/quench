//! Propagate the staged rows' frames along the shared block graph.
use super::{AbstractFrame, Flow};
use crate::dataflow::Dataflow;

impl Dataflow for Flow<'_> {
    type State = AbstractFrame;

    fn blocks(&self) -> usize {
        self.blocks.ranges.len()
    }
    fn edges(&self, block: usize) -> &[usize] {
        &self.edges[block]
    }
    fn entry_state(&self, block: usize) -> Option<AbstractFrame> {
        (block == 0).then(|| self.entry.clone())
    }
    fn join(&self, into: &mut AbstractFrame, incoming: &AbstractFrame) -> bool {
        into.join(&mut self.stage.borrow_mut(), incoming)
    }
    /// The join of the frames reaching a block along `from`'s `index`th edge. An edge running back
    /// (to a block at or before `from`) closes a cycle: once the join there has grown
    /// `WIDENING_ROUNDS` times, every word that grows again widens, so each cycle settles in
    /// finitely many rounds. A forward join only hulls, so a range a branch proved on each arm
    /// survives where the arms meet.
    fn join_edge_at(
        &self,
        from: usize,
        index: usize,
        _out: &AbstractFrame,
        into: &mut AbstractFrame,
    ) -> bool {
        let back = self.edges(from)[index] <= from;
        into.join_round(&mut self.stage.borrow_mut(), &self.sent[from][index], back)
    }
    fn transfer(&mut self, block: usize, state: &AbstractFrame) -> AbstractFrame {
        let mut frame = state.clone();
        let control = self.run(block, &mut frame);
        self.send(block, state, &frame, control);
        frame
    }
    fn transfer_edge_at(&self, block: usize, index: usize, _out: &AbstractFrame) -> AbstractFrame {
        self.sent[block][index].clone()
    }
}
