//! Skip identity prefixes of straight-line reductions. Four aligned consecutive
//! integers XOR to zero: (4k ^ (4k+1)) == ((4k+2) ^ (4k+3)) == 1.
//! Starting at zero or one therefore gives the same fold as starting at
//! limit & -4. The original rows execute the remaining one to four values.
use super::{Body, DecodeContext, Effect, ResidualProgram, Slot, Solution, Solved, prepared::isolated};
use crate::bytecode::Register;
use crate::staged::{NumberOperation, Operation, compare::Comparison, counted_loop::LoopPhase};
use crate::typed_ir::IntRange;
use crate::vm::operations::{NumberBitwise, NumberRelation};

type Row = Operation<(), ()>;

/// Only a verified reduction can supply a replacement for its counter seed.
#[derive(Clone, Copy, Debug)]
pub struct AlignedStart(Register);

impl AlignedStart {
    pub(in crate::staged) fn operation(self, destination: Register) -> NumberOperation {
        NumberOperation::Mask { destination, source: self.0, mask: -4 }
    }
}

struct Proof<'a> {
    source: &'a Body<'static>,
    context: DecodeContext<'a>,
    program: &'a ResidualProgram,
}

struct Loop {
    seed: usize,
    exit: usize,
    counter: Register,
    input: Register,
    visible: Register,
}

#[cold]
pub(super) fn shorten(program: &ResidualProgram, context: DecodeContext<'_>, solution: &mut Solution) {
    for body in solution.solved.iter_mut().flatten() {
        let Some(source) = solution.bodies[body.source as usize].as_deref() else { continue };
        let f = program.function(body.source as usize);
        if !f.handlers.is_empty() || f.kind.is_async() || f.kind.is_generator() { continue }
        let proof = Proof { source, context, program };
        for range in &source.blocks.ranges {
            let pc = range.start;
            if let Some(plan) = proof.reduction(body, pc) {
                plan.apply(body);
            }
        }
    }
}

impl Proof<'_> {
    fn row(&self, pc: usize) -> Option<Row> {
        let ins = *self.source.code.get(pc)?;
        if ins.returns_from_frame() { return None }
        Row::decode(ins, self.context)
    }

    fn unit(&self, pc: usize, reg: Register) -> Option<()> {
        let Row::LoadConst { destination, constant } = self.row(pc)? else { return None };
        (reg == destination && constant.immediate()?.as_int()? == 1).then_some(())
    }

    fn reduction(&self, body: &Solved, pc: usize) -> Option<Loop> {
        let Row::Number(NumberOperation::Bitwise(op)) = self.row(pc)? else { return None };
        if op.operation != NumberBitwise::Xor || op.left.register_index()? != op.destination {
            return None;
        }
        let visible = op.right.register_index()?;
        let plan = self.counted(body, pc, visible, op.destination)
            .or_else(|| self.compared(body, pc, visible, op.destination))?;
        self.unit(plan.seed, plan.counter)?;
        if !isolated(self.source, plan.seed, plan.exit) { return None }
        let rows = body.before.get(plan.seed..plan.exit)?;
        if !rows.iter().all(|row| row.as_ref().is_some_and(|r| r.effect.is_none())) { return None }
        let seed = body.before[plan.seed].as_ref()?;
        let limit = seed.slots[plan.input.index()].ty.int_range()?;
        if limit.min < 0 || limit.max >= i64::from(i32::MAX) || limit.max < 4 { return None }
        let total = body.before[pc].as_ref()?.slots[op.destination.index()];
        if !total.ty.is_int32() || !seed.slots[op.destination.index()].ty.is_int32() { return None }
        Some(plan)
    }

    fn compared(&self, body: &Solved, pc: usize, visible: Register, total: Register) -> Option<Loop> {
        let seed = pc.checked_sub(2)?;
        let exit = pc + 3;
        let Row::CompareJump {
            comparison: Comparison::Relation { relation: NumberRelation::LessEqual, .. },
            left, right, negate: true,
        } = self.row(pc - 1)? else { return None };
        let input = right.register_index()?;
        let Row::Number(NumberOperation::IncDec(inc)) = self.row(pc + 1)? else { return None };
        if inc.decrement || inc.source != visible || inc.destination != visible
            || left.register_index()? != visible || input == visible || input == total || visible == total
            || self.source.code[pc - 1].jump_target() as usize != exit
            || !matches!(self.row(pc + 2)?, Row::Jump)
            || self.source.code[pc + 2].jump_target() as usize != pc - 1
            || !self.source.dead_at(self.program, body.source, exit, visible)
        { return None }
        Some(Loop { seed, exit, counter: visible, input, visible })
    }

    fn counted(&self, body: &Solved, pc: usize, visible: Register, total: Register) -> Option<Loop> {
        let seed = pc.checked_sub(5)?;
        let exit = pc + 2;
        let Row::CountedLoop(prep) = self.row(pc - 2)? else { return None };
        let Row::CountedLoop(step) = self.row(pc + 1)? else { return None };
        let window = prep.window;
        let counter = window.counter();
        let Row::Move { destination, source: input } = self.row(seed + 1)? else { return None };
        let Row::Move { destination: dst, source } = self.row(pc - 1)? else { return None };
        self.unit(seed + 2, window.step())?;
        if prep.phase != LoopPhase::Prep || prep.target as usize != exit || step.window != window
            || step.phase != (LoopPhase::Step { register: visible }) || step.target as usize != pc
            || dst != visible || source != counter || destination != window.limit() || input == counter
            || total == visible || window.registers().contains(&total) || window.registers().contains(&visible)
        { return None }
        for reg in window.registers().into_iter().chain([visible]) {
            if !self.source.dead_at(self.program, body.source, exit, reg) { return None }
        }
        Some(Loop { seed, exit, counter, input, visible })
    }
}

impl Loop {
    fn apply(self, body: &mut Solved) {
        let seed = body.before[self.seed].as_mut().unwrap();
        let max = seed.slots[self.input.index()].ty.int_range().unwrap().max;
        seed.effect = Some(Effect::Align(AlignedStart(self.input)));
        let interval = Slot::of_ints(IntRange { min: 0, max: max + 1 });
        for row in body.before[self.seed + 1..self.exit].iter_mut().flatten() {
            row.slots[self.counter.index()] = interval;
            if self.visible != self.counter && row.slots[self.visible.index()].ty.is_int32() {
                row.slots[self.visible.index()] = interval;
            }
        }
    }
}
