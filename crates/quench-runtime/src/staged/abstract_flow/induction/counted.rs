//! In a unit-stride counted loop with one additive write per iteration,
//! the previous sum lies in seed + completed_iterations * increment_range.
//! The increment can be a call result. Its interval must cover every visit.
use super::{AbstractFrame, Blocks, ControlEdge, DecodeContext, IntRange, NumberOperation, Operation, Register, Update, WideInstruction, decoded};
use crate::staged::abstract_frame::Slot;
use crate::staged::counted_loop::{CountedLoop, LoopPhase};
use crate::vm::operations::CheckedInt32Stage;

#[derive(Clone)]
pub(super) struct Sum {
    head: usize,
    pc: usize,
    counter: Update,
    stride: Register,
    total: Register,
    delta: Register,
    sign: i32,
    seed: Option<IntRange>,
}

impl Sum {
    pub(super) fn discover(
        blocks: &Blocks, code: &[WideInstruction], context: DecodeContext<'_>, head: usize,
    ) -> Option<Self> {
        let body = blocks.ranges[head].clone();
        let step = CountedLoop::decode(code[body.end - 1])?;
        let LoopPhase::Step { register } = step.phase else { return None };
        if step.target as usize != body.start || body.len() < 2 || head < 2 { return None }
        let prep = CountedLoop::decode(code[body.start.checked_sub(2)?])?;
        if prep.phase != LoopPhase::Prep || prep.window != step.window || prep.target as usize != body.end {
            return None;
        }
        let pc = body.end - 2;
        let Operation::Number(NumberOperation::Arithmetic(add)) =
            decoded((code[pc], &code[pc + 1..]), context, false, None)? else { return None };
        let total = add.left.register_index()?;
        let delta = add.right.register_index()?;
        if !add.operation.is_additive() || add.destination != total || total == register
            || total == delta || step.window.registers().contains(&total)
        {
            return None;
        }
        let sign = add.operation.apply(&mut CheckedInt32Stage, 0, 1)?;
        let counter = Update { register: step.window.counter(), step: 1, start: None };
        let sum = Self { head, pc, counter, stride: step.window.step(), total, delta, sign, seed: None };
        sum.isolated(blocks, code, step).then_some(sum)
    }

    fn isolated(&self, blocks: &Blocks, code: &[WideInstruction], step: CountedLoop) -> bool {
        let entry = self.head - 1;
        let start = blocks.ranges[self.head].start;
        if blocks.ranges[entry].len() != 1 || blocks.targets[entry] != [self.head]
            || blocks.kinds[self.head].iter().any(|&kind| kind != ControlEdge::Normal)
        {
            return false;
        }
        for (from, targets) in blocks.targets.iter().enumerate() {
            if targets.contains(&entry) && from != entry - 1
                || targets.contains(&self.head) && from != entry && from != self.head
            {
                return false;
            }
        }
        for (offset, ins) in code[start - 1..=self.pc].iter().enumerate() {
            for reg in ins.written_registers() {
                if step.window.registers().contains(&reg) || reg == self.total && start - 1 + offset != self.pc {
                    return false;
                }
            }
        }
        true
    }

    fn observe(&mut self, frame: &AbstractFrame) -> Option<()> {
        if frame.slot(self.stride).ty.int_range()? != IntRange::singleton(1) { return None }
        let seed = frame.slot(self.total).ty.int_range().filter(IntRange::fits_int32)?;
        self.seed = Some(self.seed.map_or(seed, |old| old.join(seed)));
        self.counter.observe(frame)?;
        Some(())
    }

    fn bound(&self, frame: &AbstractFrame) -> Option<IntRange> {
        let iterations = self.counter.iterations(frame.slot(self.counter.register).integer_range()?)?;
        let changes = frame.slot(self.delta).ty.int_range()?.multiply(IntRange::singleton(self.sign))?;
        let prior = self.seed?.checked_add(iterations.multiply(changes)?)?;
        (prior.fits_int32() && prior.checked_add(changes)?.fits_int32()).then_some(prior)
    }
}

impl super::Induction {
    pub(super) fn enter_counted(&mut self, from: usize, sent: &[AbstractFrame]) {
        let Ok(i) = self.sums.binary_search_by_key(&(from + 1), |s| s.head) else { return };
        let [frame] = sent else { return };
        let sum = &mut self.sums[i];
        let before = (sum.seed, sum.counter.start);
        if sum.observe(frame).is_none() {
            self.sums.remove(i);
            self.changed = Some(from + 1);
        } else if before != (sum.seed, sum.counter.start) {
            self.changed = Some(from + 1);
        }
    }

    pub(in crate::staged::abstract_flow) fn refine_sum(&self, pc: usize, frame: &mut AbstractFrame) {
        if let Ok(i) = self.sums.binary_search_by_key(&pc, |s| s.pc) {
            let sum = &self.sums[i];
            if let Some(range) = sum.bound(frame) {
                let slot = frame.slot(sum.total);
                if slot.ty == super::Type::NUMBER || slot.ty.is_int32() {
                    frame.slots[sum.total.index()] = Slot::of_ints(range);
                }
            }
        }
    }
}
