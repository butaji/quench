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

mod predicate;
use predicate::Predicate;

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
    predicates: &'a [Option<Predicate>],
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

struct Guard {
    head: usize,
    register: Register,
    read: Option<(usize, IntRange)>,
}

struct Cap {
    at: usize,
    source: Register,
    lower: Option<Ceiling>,
    upper: Ceiling,
}

#[cold]
pub(super) fn shorten(stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>, solution: &mut Solution) {
    let predicates: Vec<_> = solution.solved.iter().map(|body| {
        Predicate::prove(stage, program, context, solution, body.as_ref()?)
    }).collect();
    for body in solution.solved.iter_mut().flatten() {
        let Some(source) = solution.bodies[body.source as usize].as_deref() else { continue };
        let f = program.function(body.source as usize);
        if !f.handlers.is_empty() || f.kind.is_async() || f.kind.is_generator() { continue }
        let proof = Proof { stage, predicates: &predicates, source, context, program };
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
        let guard = self.guard(body, pc, visible).or_else(|| self.direct(body, pc, visible));
        let head = guard.as_ref().map_or(pc, |g| g.head);
        let read = guard.as_ref().and_then(|g| g.read.map(|(at, _)| g.head..=at));
        let cycle = self.counted(body, head, pc, visible, total)
            .or_else(|| self.compared(body, head, pc, visible, total))?;
        self.unit(cycle.seed, cycle.counter)?;
        let seed = body.before[cycle.seed].as_ref()?;
        let limit = seed.slots[cycle.input.index()].ty.int_range()?;
        if limit.min < 0 || limit.max >= i64::from(i32::MAX) || limit.max < 4 { return None }
        if !seed.slots[total.index()].ty.is_int32() || !body.before[pc].as_ref()?.slots[total.index()].ty.is_int32() {
            return None;
        }
        let cap = if let Some(g) = guard {
            Some(self.cap(body, &cycle, g, total)?)
        } else { None };
        let start = cap.as_ref().map_or(cycle.seed, |c| c.at.min(cycle.seed));
        if !isolated(self.source, start, cycle.exit) { return None }
        // The independent preheader between the copy and seed was checked by limit_copy.
        let start = start.max(cycle.seed.saturating_sub(1));
        let rows = body.before.get(start..cycle.exit)?;
        for (pc, row) in (start..).zip(rows) {
            if !read.as_ref().is_some_and(|r| r.contains(&pc)) && row.as_ref()?.effect.is_some() { return None }
        }
        Some(Prefix { cycle, cap, maximum: limit.max })
    }

    fn guard(&self, body: &Solved, pc: usize, visible: Register) -> Option<Guard> {
        let branch = pc.checked_sub(1)?;
        let Row::CompareJump {
            comparison: Comparison::Relation { relation: NumberRelation::LessThan, .. },
            left, right, negate: true,
        } = self.row(branch)? else { return None };
        if left.register_index()? != visible || self.source.code[branch].jump_target() as usize != pc + 1 {
            return None;
        }
        let register = right.register_index()?;
        if let Some(at) = branch.checked_sub(1) {
            if let Some(Row::GetField { destination, .. }) = self.row(at) {
                if destination == register {
                    let range = data_range(self.stage, body, at, register)?;
                    return Some(Guard { head: at, register, read: Some((at, range)) });
                }
            }
        }
        Some(Guard { head: branch, register, read: None })
    }

    fn private(&self, body: &Solved, cycle: &Loop, total: Register, g: &Guard) -> Option<()> {
        let live = |r| [cycle.counter, cycle.visible, cycle.limit, total].contains(&r)
            || cycle.counted.as_ref().is_some_and(|c| c.step == r);
        if live(g.register) { return None }
        let Some((at, _)) = g.read else { return Some(()) };
        let dead = |r| self.source.dead_at(self.program, body.source, cycle.exit, r);
        if !dead(g.register) { return None }
        if let Row::GetField { base, .. } = self.row(at)? {
            let receiver = base.register_index()?;
            if live(receiver) || receiver == g.register { return None }
        }
        for pc in g.head..at {
            let destination = match (self.row(pc)?, body.before[pc].as_ref()?.effect) {
                (Row::Move { destination, .. }, None) => destination,
                (Row::Number(NumberOperation::Arithmetic(add)), None) if pc + 1 == at => {
                    let offset = add.right.register_index()?;
                    if live(offset) || offset == g.register || offset == add.destination { return None }
                    add.destination
                }
                (Row::LoadEnvLocal { destination, .. }, Some(Effect::Environment { value, write: false, .. }))
                    if pc == g.head && super::closure(self.stage, value).is_some() => destination,
                _ => return None,
            };
            if live(destination) || !dead(destination) { return None }
        }
        Some(())
    }

    /// Clip only a private loop-limit copy. Both inputs must already be
    /// available before the first replacement. No guest binding is changed.
    fn cap(&self, body: &Solved, cycle: &Loop, guard: Guard, total: Register) -> Option<Cap> {
        self.private(body, cycle, total, &guard)?;
        let threshold = guard.register;
        let (at, source) = if cycle.counted.is_some() {
            (cycle.seed + 1, cycle.input)
        } else {
            self.limit_copy(body, cycle, total, guard.read.is_some())?
        };
        let before = body.before[at.min(cycle.seed)].as_ref()?;
        let range = match guard.read {
            Some((_, range)) => range,
            None => before.slots[threshold.index()].ty.int_range()?,
        };
        if range.min < 0 || !range.fits_int32() || !before.slots[source.index()].ty.is_int32() {
            return None;
        }
        let (lower, upper) = if guard.read.is_some() {
            (Some(Ceiling::Constant(range.min as i32)), Ceiling::Constant(range.max as i32))
        } else {
            let bound = Ceiling::Register(threshold);
            ((at > cycle.seed).then_some(bound), bound)
        };
        Some(Cap { at, source, lower, upper })
    }

    /// The loop bound may be copied before other inputs are selected. Clip
    /// it only across forward paths that neither observe nor redefine it.
    /// A live threshold register still requires an adjacent copy.
    fn limit_copy(&self, body: &Solved, cycle: &Loop, total: Register, solved: bool) -> Option<(usize, Register)> {
        use crate::bytecode::{Op, unfold};
        let init = cycle.seed.checked_sub(1)?;
        let Row::LoadConst { destination, .. } = self.row(init)? else { return None };
        if destination != total || !self.source.dead_at(self.program, body.source, cycle.exit, cycle.limit) {
            return None;
        }
        for at in (0..init).rev() {
            let ins = self.source.code[at];
            if ins.returns_from_frame() || ins.writes_current_this() { return None }
            if ins.defined_register() == Some(cycle.limit) {
                let Row::Move { source, .. } = self.row(at)? else { return None };
                if body.before[at].as_ref()?.effect.is_some() { return None }
                return Some((at, source));
            }
            if !solved { return None }
            match ins.op() {
                Op::Jump | Op::JumpFalse if (at + 1..=init).contains(&(ins.jump_target() as usize)) => {}
                Op::LoadConst | Op::Move | Op::LoadName | Op::GetField | Op::GetIndex => {}
                _ => return None,
            }
            let mut observed = false;
            if !unfold::visit_reads(ins, &mut |r| observed |= r == cycle.limit) || observed { return None }
        }
        None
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

/// Below the lower endpoint every index passes, and from the upper endpoint
/// on every index fails. Between them execute the original read and test.
fn data_range(stage: &Abstract, body: &Solved, pc: usize, reg: Register) -> Option<IntRange> {
    let row = body.before[pc].as_ref()?;
    let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
    let site = views::single(stage, base)?;
    if dst != reg || stage.objects.released.contains(site as usize)
        || stage.objects.links.contains_key(&site) || !stage.data_field(site, atom)
    { return None }
    body.before[pc + 1].as_ref()?.slots[reg.index()].ty.int_range()
}
