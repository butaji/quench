//! Skip identity prefixes of isolated reductions. Four aligned consecutive
//! integers XOR to zero: (4k ^ (4k+1)) == ((4k+2) ^ (4k+3)) == 1.
//! Starting at zero or one therefore gives the same fold as starting at
//! limit & -4. For a strict guard i < t, bound the loop by min(limit, t).
//! Every omitted suffix iteration fails the guard, and the guard still
//! decides equality. The original rows execute the last one to four values.
use crate::staged::{abstract_frame::Access, numeric::Ceiling};
use super::{Abstract, views, Body, DecodeContext, Effect, ResidualProgram, Slot, Solution, Solved, prepared::isolated};
use crate::bytecode::Register;
use crate::staged::{NumberOperation, Operation, compare::Comparison, counted_loop::LoopPhase};
use crate::typed_ir::IntRange;
use crate::vm::operations::{NumberBitwise, NumberRelation};

type Row = Operation<(), ()>;

/// The only producers are verified, isolated reductions. A strict guard
/// remains in the loop, so the last iteration may perform no update.
#[derive(Clone, Copy, Debug)]
pub struct AlignedStart {
    source: Register,
    ceiling: Option<Ceiling>,
    mask: i32,
}

impl AlignedStart {
    pub(in crate::staged) fn operation(self, destination: Register) -> NumberOperation {
        let Self { source, ceiling, mask } = self;
        NumberOperation::Mask { destination, source, ceiling, mask }
    }
}

struct Proof<'a> {
    stage: &'a Abstract,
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
    limit: Register,
    counted: Option<Counted>,
}

struct Counted {
    step: Register,
    head: usize,
}

struct Prefix {
    cycle: Loop,
    cap: Option<Cap>,
    maximum: i64,
}

struct Cap {
    at: usize,
    source: Register,
    lower: Option<Ceiling>,
    upper: Ceiling,
}

#[cold]
pub(super) fn shorten(stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>, solution: &mut Solution) {
    for body in solution.solved.iter_mut().flatten() {
        let Some(source) = solution.bodies[body.source as usize].as_deref() else { continue };
        let f = program.function(body.source as usize);
        if !f.handlers.is_empty() || f.kind.is_async() || f.kind.is_generator() { continue }
        let proof = Proof { stage, source, context, program };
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

    fn reduction(&self, body: &Solved, pc: usize) -> Option<Prefix> {
        let Row::Number(NumberOperation::Bitwise(op)) = self.row(pc)? else { return None };
        let total = op.destination;
        if op.operation != NumberBitwise::Xor || op.left.register_index()? != total {
            return None;
        }
        let visible = op.right.register_index()?;
        let threshold = self.guard(pc, visible);
        let branch = pc - usize::from(threshold.is_some());
        let read = threshold.and_then(|reg| self.field_before(branch, reg));
        let head = read.unwrap_or(branch);
        let cycle = self.counted(body, head, pc, visible, total)
            .or_else(|| self.compared(body, head, pc, visible, total))?;
        self.unit(cycle.seed, cycle.counter)?;
        let seed = body.before[cycle.seed].as_ref()?;
        let limit = seed.slots[cycle.input.index()].ty.int_range()?;
        if limit.min < 0 || limit.max >= i64::from(i32::MAX) || limit.max < 4 { return None }
        if !seed.slots[total.index()].ty.is_int32() || !body.before[pc].as_ref()?.slots[total.index()].ty.is_int32() {
            return None;
        }
        let cap = if let Some(reg) = threshold {
            Some(self.cap(body, &cycle, reg, total, read)?)
        } else { None };
        let start = cap.as_ref().map_or(cycle.seed, |c| c.at.min(cycle.seed));
        if !isolated(self.source, start, cycle.exit) { return None }
        let rows = body.before.get(start..cycle.exit)?;
        for (pc, row) in (start..).zip(rows) {
            if Some(pc) != read && row.as_ref()?.effect.is_some() { return None }
        }
        Some(Prefix { cycle, cap, maximum: limit.max })
    }

    fn guard(&self, pc: usize, visible: Register) -> Option<Register> {
        let branch = pc.checked_sub(1)?;
        let Row::CompareJump {
            comparison: Comparison::Relation { relation: NumberRelation::LessThan, .. },
            left, right, negate: true,
        } = self.row(branch)? else { return None };
        if left.register_index()? != visible || self.source.code[branch].jump_target() as usize != pc + 1 {
            return None;
        }
        right.register_index()
    }

    fn field_before(&self, branch: usize, reg: Register) -> Option<usize> {
        let pc = branch.checked_sub(1)?;
        let Row::GetField { destination, .. } = self.row(pc)? else { return None };
        (destination == reg).then_some(pc)
    }

    /// An isolated body cannot change a private data field. Keep its read in
    /// place. Below the lower endpoint every index passes, and from the upper
    /// endpoint on every index fails. Between them execute the original rows.
    fn field_range(&self, body: &Solved, pc: usize, cycle: &Loop, reg: Register) -> Option<IntRange> {
        let Row::GetField { base: receiver, .. } = self.row(pc)? else { return None };
        let receiver = receiver.register_index()?;
        let row = body.before[pc].as_ref()?;
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let site = views::single(self.stage, base)?;
        if dst != reg || [reg, cycle.visible, cycle.counter].contains(&receiver)
            || !self.source.dead_at(self.program, body.source, cycle.exit, reg)
            || self.stage.objects.released.contains(site as usize)
            || self.stage.objects.links.contains_key(&site)
            || !self.stage.data_field(site, atom)
        { return None }
        body.before[pc + 1].as_ref()?.slots[reg.index()].ty.int_range()
    }

    /// Clip only a private loop-limit copy. Both inputs must already be
    /// available before the first replacement. No guest binding is changed.
    fn cap(&self, body: &Solved, cycle: &Loop, threshold: Register, total: Register, read: Option<usize>) -> Option<Cap> {
        if [cycle.counter, cycle.visible, cycle.limit, total].contains(&threshold) { return None }
        let (at, source) = if let Some(counted) = &cycle.counted {
            if counted.step == threshold { return None }
            (cycle.seed + 1, cycle.input)
        } else {
            let at = cycle.seed.checked_sub(2)?;
            let Row::Move { destination, source } = self.row(at)? else { return None };
            let Row::LoadConst { destination: init, .. } = self.row(at + 1)? else { return None };
            if destination != cycle.limit || init != total { return None }
            if !self.source.dead_at(self.program, body.source, cycle.exit, cycle.limit) { return None }
            (at, source)
        };
        let before = body.before[at.min(cycle.seed)].as_ref()?;
        let range = match read {
            Some(pc) => self.field_range(body, pc, cycle, threshold)?,
            None => before.slots[threshold.index()].ty.int_range()?,
        };
        if range.min < 0 || !range.fits_int32() || !before.slots[source.index()].ty.is_int32() {
            return None;
        }
        let (lower, upper) = if read.is_some() {
            (Some(Ceiling::Constant(range.min as i32)), Ceiling::Constant(range.max as i32))
        } else {
            let bound = Ceiling::Register(threshold);
            ((at > cycle.seed).then_some(bound), bound)
        };
        Some(Cap { at, source, lower, upper })
    }

    fn compared(&self, body: &Solved, head: usize, pc: usize, visible: Register, total: Register) -> Option<Loop> {
        let seed = head.checked_sub(2)?;
        let exit = pc + 3;
        let Row::CompareJump {
            comparison: Comparison::Relation { relation: NumberRelation::LessEqual, .. },
            left, right, negate: true,
        } = self.row(head - 1)? else { return None };
        let input = right.register_index()?;
        let Row::Number(NumberOperation::IncDec(inc)) = self.row(pc + 1)? else { return None };
        if inc.decrement || inc.source != visible || inc.destination != visible
            || left.register_index()? != visible || input == visible || input == total || visible == total
            || self.source.code[head - 1].jump_target() as usize != exit
            || !matches!(self.row(pc + 2)?, Row::Jump)
            || self.source.code[pc + 2].jump_target() as usize != head - 1
            || !self.source.dead_at(self.program, body.source, exit, visible)
        { return None }
        Some(Loop { seed, exit, counter: visible, input, visible, limit: input, counted: None })
    }

    fn counted(&self, body: &Solved, head: usize, pc: usize, visible: Register, total: Register) -> Option<Loop> {
        let seed = head.checked_sub(5)?;
        let exit = pc + 2;
        let Row::CountedLoop(prep) = self.row(head - 2)? else { return None };
        let Row::CountedLoop(step) = self.row(pc + 1)? else { return None };
        let window = prep.window;
        let counter = window.counter();
        let Row::Move { destination, source: input } = self.row(seed + 1)? else { return None };
        let Row::Move { destination: dst, source } = self.row(head - 1)? else { return None };
        self.unit(seed + 2, window.step())?;
        if prep.phase != LoopPhase::Prep || prep.target as usize != exit || step.window != window
            || step.phase != (LoopPhase::Step { register: visible }) || step.target as usize != head
            || dst != visible || source != counter || destination != window.limit() || input == counter
            || total == visible || window.registers().contains(&total) || window.registers().contains(&visible)
        { return None }
        for reg in window.registers().into_iter().chain([visible]) {
            if !self.source.dead_at(self.program, body.source, exit, reg) { return None }
        }
        let counted = Some(Counted { step: window.step(), head });
        Some(Loop { seed, exit, counter, input, visible, limit: window.limit(), counted })
    }
}

impl Prefix {
    fn apply(self, body: &mut Solved) {
        let Self { cycle, cap, maximum } = self;
        let mut ceiling = None;
        if let Some(cap) = cap {
            // The counted form seeds the counter before copying the limit.
            // The compared form can reuse the clipped limit for an exact guard.
            ceiling = cap.lower;
            body.before[cap.at].as_mut().unwrap().effect = Some(Effect::Align(AlignedStart {
                source: cap.source, ceiling: Some(cap.upper), mask: !0,
            }));
            let bounds = Slot::of_ints(IntRange { min: 0, max: maximum });
            for row in body.before[cap.at + 1..cycle.exit].iter_mut().flatten() {
                row.slots[cycle.limit.index()] = bounds;
            }
        }
        body.before[cycle.seed].as_mut().unwrap().effect = Some(Effect::Align(AlignedStart {
            source: cycle.input, ceiling, mask: -4,
        }));
        let interval = Slot::of_ints(IntRange { min: 0, max: maximum + 1 });
        for row in body.before[cycle.seed + 1..cycle.exit].iter_mut().flatten() {
            row.slots[cycle.counter.index()] = interval;
        }
        if let Some(counted) = cycle.counted {
            for row in body.before[counted.head..cycle.exit].iter_mut().flatten() {
                row.slots[cycle.visible.index()] = interval;
            }
        }
    }
}
