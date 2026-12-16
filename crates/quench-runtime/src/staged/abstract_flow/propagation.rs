//! Propagate the staged rows' frames along the shared block graph.
use super::{AbstractFrame, Edge, Flow};
use crate::dataflow::Dataflow;

impl Dataflow for Flow<'_> {
    type State = AbstractFrame;

    fn blocks(&self) -> usize {
        self.blocks.ranges.len()
    }
    fn edges(&self, _block: usize) -> &[usize] {
        &self.edges
    }
    fn entry_state(&self, block: usize) -> Option<AbstractFrame> {
        (block == 0).then(|| self.entry.successor())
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
        let target = self.edges(from)[index];
        // A mask describes the input of the destination, including uses on
        // subsequent iterations. Never project the edge's non-register facts.
        let live = match self.demand {
            super::Demand::LiveOperands(masks) => masks.get(self.blocks.ranges[target].start),
            _ => None,
        };
        into.join_round(&mut self.stage.borrow_mut(), &self.sent[index], target <= from, live.as_ref())
            || self.induction.changed(target)
    }
    fn transfer(&mut self, block: usize, state: &AbstractFrame) -> AbstractFrame {
        let mut frame = state.clone();
        let control = self.run(block, &mut frame);
        self.send(block, state, &frame, control);
        frame
    }
    fn transfer_edge_at(&self, _block: usize, index: usize, _out: &AbstractFrame) -> AbstractFrame {
        self.sent[index].successor()
    }
}

/// `out` sent along `edge`: the registers its row proved a narrower type of there.
pub(super) fn refined(out: &AbstractFrame, edge: Edge) -> AbstractFrame {
    let mut frame = out.successor();
    for &(register, ty, _) in out.refinements.iter().filter(|refinement| refinement.2 == edge) {
        // An inductive bound can describe more than this visit's exact
        // result. Replace its word too, so no first-iteration constant survives.
        if let Some(range) = ty.int_range()
            && range.fits_int32()
            && frame.slot(register).ty.is_int32()
            && !ty.is_subtype(frame.slot(register).ty)
        {
            frame.slots[register.index()] = super::Slot::of_ints(range);
        } else {
            frame.narrow(register, ty);
        }
    }
    for &(register, reals, _) in out.bounds.iter().filter(|bound| bound.2 == edge) {
        frame.bound(register, reals);
    }
    frame
}


impl AbstractFrame {
    /// Widening counts growth at the destination join. A caller's entry
    /// count and a preceding loop's visits are not facts about this join.
    /// Edge proofs belong to the source row. Each successor borrows only
    /// its own proofs in `refined` and carries the resulting facts onward.
    pub(super) fn successor(&self) -> Self {
        Self {
            copies: self.copies.clone(),
            present: self.present,
            slots: self.slots.clone(),
            this: self.this,
            refinements: Vec::new(),
            rounds: 0,
            constants: self.constants.clone(),
            at: self.at,
            effect: self.effect,
            tagged: self.tagged,
            compared: self.compared,
            bounds: Vec::new(),
            stored: self.stored.clone(),
        }
    }
}
