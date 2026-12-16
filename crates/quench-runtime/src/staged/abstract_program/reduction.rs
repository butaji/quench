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

mod cycle;
mod predicate;

const XOR_PERIOD: i32 = 4;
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
    read: Option<Read>,
}

#[derive(Clone, Copy)]
struct Read {
    at: usize,
    range: IntRange,
    supply: Option<predicate::Supply>,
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
        let read = guard.as_ref().and_then(|g| g.read.map(|r| g.head..=r.at));
        let cycle = self.counted(body, head, pc, visible, total)
            .or_else(|| self.compared(body, head, pc, visible, total))?;
        let maximum = self.maximum(body, &cycle, total, pc)?;
        let cap = if let Some(g) = guard {
            Some(self.cap(body, &cycle, g, total)?)
        } else { None };
        let start = cap.as_ref().map_or(cycle.seed, |c| c.at.min(cycle.seed));
        self.isolated_body(body, start, &cycle, read)?;
        Some(Prefix { cycle, cap, maximum })
    }

    fn isolated_body(&self, body: &Solved, start: usize, cycle: &Loop,
                     read: Option<core::ops::RangeInclusive<usize>>) -> Option<()> {
        if !isolated(self.source, start, cycle.exit) { return None }
        // The independent preheader between the copy and seed was checked by limit_copy.
        let start = start.max(cycle.seed.saturating_sub(1));
        let rows = body.before.get(start..cycle.exit)?;
        for (pc, row) in (start..).zip(rows) {
            if !read.as_ref().is_some_and(|r| r.contains(&pc)) && row.as_ref()?.effect.is_some() { return None }
        }
        Some(())
    }

    fn maximum(&self, body: &Solved, cycle: &Loop, total: Register, pc: usize) -> Option<i64> {
        self.unit(cycle.seed, cycle.counter)?;
        let seed = body.before[cycle.seed].as_ref()?;
        let limit = seed.slots[cycle.input.index()].ty.int_range()?;
        if limit.min < 0 || limit.max >= i64::from(i32::MAX) || limit.max < i64::from(XOR_PERIOD) { return None }
        if !seed.slots[total.index()].ty.is_int32() || !body.before[pc].as_ref()?.slots[total.index()].ty.is_int32() {
            return None;
        }
        Some(limit.max)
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
        if let Some(at) = self.field_before(branch, register) {
            let read = Read { at, range: data_range(self.stage, body, at, register)?, supply: None };
            return Some(Guard { head: at, register, read: Some(read) });
        }
        Some(Guard { head: branch, register, read: None })
    }

    fn field_before(&self, branch: usize, register: Register) -> Option<usize> {
        let at = branch.checked_sub(1)?;
        let Row::GetField { destination, .. } = self.row(at)? else { return None };
        (destination == register).then_some(at)
    }

    fn private(&self, body: &Solved, cycle: &Loop, total: Register, g: &Guard) -> Option<()> {
        let live = |r| [cycle.counter, cycle.visible, cycle.limit, total].contains(&r)
            || cycle.counted.as_ref().is_some_and(|c| c.step == r);
        if live(g.register) { return None }
        let Some(read) = g.read else { return Some(()) };
        let dead = |r| self.source.dead_at(self.program, body.source, cycle.exit, r);
        if !dead(g.register) { return None }
        let changed = |r| live(r) || r == g.register;
        self.stable_input(read, &changed)?;
        for pc in g.head..read.at {
            let dst = self.temporary(body, pc, g.head, read, &changed)?;
            if live(dst) || !dead(dst) || read.supply.is_some_and(|s| s.source == dst) { return None }
        }
        Some(())
    }

    fn stable_input(&self, read: Read, changed: &impl Fn(Register) -> bool) -> Option<()> {
        if let Row::GetField { base, .. } = self.row(read.at)? {
            if changed(base.register_index()?) { return None }
        }
        (!read.supply.is_some_and(|s| changed(s.source))).then_some(())
    }

    /// Only proved argument setup may appear between the guard entry and the call.
    fn temporary(&self, body: &Solved, pc: usize, head: usize, read: Read,
                 changed: &impl Fn(Register) -> bool) -> Option<Register> {
        match (self.row(pc)?, body.before[pc].as_ref()?.effect) {
            (Row::Move { destination, .. }, None) => Some(destination),
            (Row::Move { destination, .. }, Some(Effect::Environment { write: true, .. }))
                if read.supply.is_some_and(|s| s.at == pc) => Some(destination),
            (Row::Number(NumberOperation::Arithmetic(add)), None) if pc + 1 == read.at => {
                let offset = add.right.register_index()?;
                (!changed(offset) && offset != add.destination).then_some(add.destination)
            }
            (Row::LoadEnvLocal { destination, .. }, Some(Effect::Environment { value, write: false, .. }))
                if pc == head && super::closure(self.stage, value).is_some() => Some(destination),
            _ => None,
        }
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
            Some(read) => read.range,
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


}

impl Cap {
    fn apply(self, body: &mut Solved, cycle: &Loop, maximum: i64) -> Option<Ceiling> {
        body.before[self.at].as_mut().unwrap().effect = Some(Effect::Align(AlignedStart {
            source: self.source, ceiling: Some(self.upper), mask: !0,
        }));
        let bounds = Slot::of_ints(IntRange { min: 0, max: maximum });
        for row in body.before[self.at + 1..cycle.exit].iter_mut().flatten() {
            row.slots[cycle.limit.index()] = bounds;
        }
        self.lower
    }
}

impl Prefix {
    fn apply(self, body: &mut Solved) {
        let Self { cycle, cap, maximum } = self;
        let ceiling = cap.and_then(|cap| cap.apply(body, &cycle, maximum));
        body.before[cycle.seed].as_mut().unwrap().effect = Some(Effect::Align(AlignedStart {
            source: cycle.input, ceiling, mask: -XOR_PERIOD,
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
