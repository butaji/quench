//! Propagate the staged rows' frames along the shared block graph.
use super::{AbstractControl, AbstractFrame, Edge, Flow};
use crate::dataflow::Dataflow;
use crate::staged::abstract_frame::Join;
use crate::staged::abstract_word::AbstractCond;

impl Flow<'_> {
    /// An operand-only view asks for a machine kind. If the test leaves
    /// both edges possible with no numeric bound or type refinement, widen
    /// growth at its next backedge directly. This never proves the kind:
    /// the staged arithmetic must still preserve it over the widened input.
    fn observe_test(
        &mut self,
        block: usize,
        frame: &AbstractFrame,
        control: Option<AbstractControl>,
    ) {
        if matches!(control, Some(AbstractControl::Branch(AbstractCond::Unknown)))
            && frame.bounds.is_empty()
            && frame.refinements.is_empty()
            && let Some(headers) = self.open.as_mut().and_then(|open| open.unconstrained.as_mut())
        {
            headers.insert(block);
        }
    }

    fn edge_join(&self, from: usize, target: usize) -> Join {
        if target > from {
            return Join::Forward;
        }
        match self.open.as_ref().and_then(|open| open.unconstrained.as_ref()) {
            Some(headers) if headers.contains(target) => Join::UnconstrainedCycle,
            _ => Join::Cycle,
        }
    }
}

impl Dataflow for Flow<'_> {
    type State = AbstractFrame;

    fn blocks(&self) -> usize {
        self.end_block
    }
    fn edges(&self, _block: usize) -> &[usize] {
        &self.outgoing.targets
    }
    fn entry_state(&self, block: usize) -> Option<AbstractFrame> {
        self.blocks.ranges[block].contains(&(self.entry.at.1 as usize)).then(|| self.entry.successor())
    }
    fn join(&self, into: &mut AbstractFrame, incoming: &AbstractFrame) -> bool {
        into.join(&mut self.stage.borrow_mut(), incoming)
    }
    /// Join only after the target has an input. An ordinary cycle waits
    /// for repeated growth. A reactive test without constraints can widen
    /// immediately. Forward joins always keep the bounds from both arms.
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
            super::Demand::LiveOperands(masks) | super::Demand::ReactiveOperands(masks) => {
                masks.get(self.blocks.ranges[target].start)
            }
            _ => None,
        };
        into.join_round(
            &mut self.stage.borrow_mut(),
            &self.outgoing.frames[index],
            self.edge_join(from, target),
            live.as_ref(),
        ) || self.induction.changed(target)
    }
    fn transfer(&mut self, block: usize, state: &AbstractFrame) -> AbstractFrame {
        let mut frame = state.clone();
        let control = self.run(block, &mut frame);
        self.observe_test(block, &frame, control);
        self.send(block, state, &frame, control);
        frame
    }
    fn transfer_edge_at(&self, _block: usize, index: usize, _out: &AbstractFrame) -> AbstractFrame {
        self.outgoing.frames[index].successor()
    }
}

/// Only the current transfer's edges can be observed by the worklist.
/// Build each proof directly in the slot the join will borrow. Distinct
/// edges into the same target still carry independent proofs.
#[derive(Default)]
pub(super) struct Outgoing {
    targets: Vec<usize>,
    frames: Vec<AbstractFrame>,
}

/// During construction the previous transfer may still own spare frames.
/// Only finishing the batch makes it available to the solver.
pub(super) struct Building(Outgoing);

impl Outgoing {
    /// Induction has seen both branch arms. Publish only demanded edges,
    /// moving each frame with its target and preserving their order.
    pub(super) fn restrict(&mut self, end: usize) {
        let mut kept = 0;
        for i in 0..self.targets.len() {
            if self.targets[i] < end {
                if kept != i {
                    self.targets.swap(kept, i);
                    self.frames.swap(kept, i);
                }
                kept += 1;
            }
        }
        self.targets.truncate(kept);
        self.frames.truncate(kept);
    }

    pub(super) fn begin(mut self) -> Building {
        self.targets.clear();
        Building(self)
    }
}

impl Building {
    pub(super) fn push(&mut self, target: usize, source: &AbstractFrame) -> &mut AbstractFrame {
        let Outgoing { targets, frames } = &mut self.0;
        let index = targets.len();
        targets.push(target);
        if index == frames.len() {
            frames.push(source.successor());
        } else {
            frames[index] = source.successor();
        }
        &mut frames[index]
    }

    pub(super) fn refine(&mut self, target: usize, out: &AbstractFrame, edge: Edge) -> &mut AbstractFrame {
        let frame = self.push(target, out);
        refine(frame, out, edge);
        frame
    }

    pub(super) fn finish(
        self,
        block: usize,
        induction: &mut super::induction::Induction,
    ) -> Outgoing {
        let mut batch = self.0;
        batch.frames.truncate(batch.targets.len());
        induction.send(block, &batch.targets, &mut batch.frames);
        batch
    }
}

/// Apply only the facts the terminating row proved along this edge.
fn refine(frame: &mut AbstractFrame, out: &AbstractFrame, edge: Edge) {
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
}

impl AbstractFrame {
    /// Widening counts growth at the destination join. A caller's entry
    /// count and a preceding loop's visits are not facts about this join.
    /// Edge proofs belong to the source row. Each successor borrows only
    /// its own proofs in `refine` and carries the resulting facts onward.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
