use super::*;

use crate::bytecode::{LoopWindow, Op, unfold};

impl Proof<'_> {
    /// The loop bound may be copied before other inputs are selected. Clip
    /// it only across forward paths that neither observe nor redefine it.
    /// A live threshold register still requires an adjacent copy.
    pub(super) fn limit_copy(
        &self, body: &Solved, cycle: &Loop, total: Register, solved: bool,
    ) -> Option<(usize, Register)> {
        let init = cycle.seed.checked_sub(1)?;
        let Row::LoadConst { destination, .. } = self.row(init)? else { return None };
        if destination != total || !self.source.dead_at(self.program, body.source, cycle.exit, cycle.limit) {
            return None;
        }
        self.find_limit_copy(body, cycle, init, solved)
    }

    fn find_limit_copy(&self, body: &Solved, cycle: &Loop, init: usize, solved: bool) -> Option<(usize, Register)> {
        for at in (0..init).rev() {
            let ins = self.source.code[at];
            if ins.returns_from_frame() || ins.writes_current_this() { return None }
            if ins.defined_register() == Some(cycle.limit) {
                let Row::Move { source, .. } = self.row(at)? else { return None };
                if body.before[at].as_ref()?.effect.is_some() { return None }
                return Some((at, source));
            }
            if !self.safe_between(ins, at, init, cycle.limit, solved) { return None }
        }
        None
    }

    fn safe_between(&self, ins: crate::bytecode::WideInstruction, at: usize, init: usize,
        limit: Register, solved: bool) -> bool {
        if !solved { return false }
        let allowed = match ins.op() {
            Op::Jump | Op::JumpFalse => (at + 1..=init).contains(&(ins.jump_target() as usize)),
            Op::LoadConst | Op::Move | Op::LoadName | Op::GetField | Op::GetIndex => true,
            _ => false,
        };
        let mut observed = false;
        allowed && unfold::visit_reads(ins, &mut |reg| observed |= reg == limit) && !observed
    }

    pub(super) fn compared(
        &self, body: &Solved, head: usize, pc: usize, visible: Register, total: Register,
    ) -> Option<Loop> {
        let test = head.checked_sub(1)?;
        let seed = test.checked_sub(1)?;
        let exit = self.increment_back_to(pc + 1, visible, test)?;
        let input = self.inclusive_limit(test, visible)?;
        if [visible, total].contains(&input) || visible == total
            || self.source.code[test].jump_target() as usize != exit
            || !self.source.dead_at(self.program, body.source, exit, visible)
        { return None }
        Some(Loop { seed, exit, counter: visible, input, visible, limit: input, counted: None })
    }

    fn inclusive_limit(&self, test: usize, visible: Register) -> Option<Register> {
        let Row::CompareJump {
            comparison: Comparison::Relation { relation: NumberRelation::LessEqual, .. },
            left, right, negate: true,
        } = self.row(test)? else { return None };
        let input = right.register_index()?;
        (left.register_index()? == visible).then_some(input)
    }

    fn increment_back_to(&self, at: usize, visible: Register, test: usize) -> Option<usize> {
        let Row::Number(NumberOperation::IncDec(inc)) = self.row(at)? else { return None };
        let back = at + 1;
        if inc.decrement || inc.source != visible || inc.destination != visible
            || !matches!(self.row(back)?, Row::Jump) || self.source.code[back].jump_target() as usize != test
        { return None }
        Some(back + 1)
    }

    pub(super) fn counted(
        &self, body: &Solved, head: usize, pc: usize, visible: Register, total: Register,
    ) -> Option<Loop> {
        let step = pc + 1;
        let exit = step + 1;
        let window = self.window(head, step, visible)?;
        let seed = head.checked_sub(WINDOW_DEFINITIONS + COUNTED_ENTRY)?;
        let input = self.window_input(window, seed)?;
        let counter = window.counter();
        if total == visible || window.registers().contains(&total) || window.registers().contains(&visible) {
            return None;
        }
        for reg in window.registers().into_iter().chain([visible]) {
            if !self.source.dead_at(self.program, body.source, exit, reg) { return None }
        }
        let counted = Some(Counted { step: window.step(), head });
        Some(Loop { seed, exit, counter, input, visible, limit: window.limit(), counted })
    }

    fn window(&self, head: usize, back: usize, visible: Register) -> Option<LoopWindow> {
        let Row::CountedLoop(prep) = self.row(head.checked_sub(COUNTED_ENTRY)?)? else { return None };
        let Row::CountedLoop(step) = self.row(back)? else { return None };
        let Row::Move { destination, source } = self.row(head - 1)? else { return None };
        if prep.phase != LoopPhase::Prep || prep.target as usize != back + 1 || step.window != prep.window
            || step.phase != (LoopPhase::Step { register: visible }) || step.target as usize != head
            || destination != visible || source != prep.window.counter()
        { return None }
        Some(prep.window)
    }

    fn window_input(&self, window: LoopWindow, seed: usize) -> Option<Register> {
        let copy = seed + 1;
        let Row::Move { destination, source } = self.row(copy)? else { return None };
        self.unit(copy + 1, window.step())?;
        (destination == window.limit() && source != window.counter()).then_some(source)
    }
}

// Prep and the copy of the initial counter follow the three window definitions.
const WINDOW_DEFINITIONS: usize = 3;
const COUNTED_ENTRY: usize = 2;
