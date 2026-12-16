//! A direct call can carry a guard interval across an activation. Prove
//! the callee independently, then substitute proved argument origins at the
//! call edge. The projected body still executes the original call.
use super::*;
use crate::bytecode::{unfold, WideInstruction};
use crate::staged::abstract_stage::Site;
use crate::staged::{Invocation, Callee};

#[derive(Clone, Copy)]
pub(super) enum Predicate {
    Field(IntRange),
    Bound { range: IntRange, slot: u16, site: Site },
    Captured(i32),
}

const AFTER_FIELD: usize = 2;

impl Predicate {
    pub(super) fn prove(
        stage: &Abstract,
        program: &ResidualProgram,
        context: DecodeContext<'_>,
        solution: &Solution,
        body: &Solved,
    ) -> Option<Self> {
        const MAX_PARAMETERS: u16 = 2;
        let f = program.function(body.source as usize);
        if f.rest
            || !(1..=MAX_PARAMETERS).contains(&f.params)
            || f.arguments_slot.is_some()
            || !f.handlers.is_empty()
            || f.kind.is_async()
            || f.kind.is_generator()
            || !body.edge_checks.is_empty()
        {
            return None;
        }
        let homes = unfold::parameter_homes(f);
        let code = &solution.bodies[body.source as usize].as_ref()?.code;
        let (predicate, index, destination, test) = Self::input(stage, body, code, context, &homes)?;
        predicate.comparison(body, code, context, test, index, destination)
    }

    fn input(stage: &Abstract, body: &Solved, code: &[WideInstruction], context: DecodeContext<'_>,
             homes: &[(u16, Register)]) -> Option<(Self, Register, Register, usize)> {
        let first = *code.first()?;
        if first.returns_from_frame() || first.writes_current_this() { return None }
        match (homes, Row::decode(first, context)?) {
            ([(0, receiver), (1, index)], Row::GetField { base, destination, .. })
                if base.register_index()? == *receiver && receiver != index =>
                Some((Self::Field(data_range(stage, body, 0, destination)?), *index, destination, 1)),
            ([(0, index)], Row::LoadCapture { destination, .. }) if *index != destination =>
                Self::capture(stage, body, code, context, *index, destination),
            _ => None,
        }
    }

    fn capture(stage: &Abstract, body: &Solved, code: &[WideInstruction], context: DecodeContext<'_>,
               index: Register, receiver: Register) -> Option<(Self, Register, Register, usize)> {
        match body.before[0].as_ref()?.effect? {
            Effect::Constant(limit) => Some((Self::Captured(limit.as_int()?), index, receiver, 1)),
            Effect::Environment { slot, value, write: false } => {
                let site = views::single(stage, value)?;
                let ins = *code.get(1)?;
                let Row::GetField { base, destination, .. } = Row::decode(ins, context)? else { return None };
                if ins.returns_from_frame() || ins.writes_current_this() || base.register_index()? != receiver {
                    return None;
                }
                let range = data_range(stage, body, 1, destination)?;
                Some((Self::Bound { range, slot, site }, index, destination, AFTER_FIELD))
            }
            _ => None,
        }
    }

    fn comparison(
        self,
        body: &Solved,
        code: &[WideInstruction],
        context: DecodeContext<'_>,
        test: usize,
        index: Register,
        destination: Register,
    ) -> Option<Self> {
        let argument = body.before.get(test)?.as_ref()?.slots[index.index()].ty;
        if index == destination || !(argument.is_int32() || argument == crate::typed_ir::Type::NUMBER) {
            return None;
        }
        let (compare, fused) = code.get(test)?.split_return();
        let Row::Number(NumberOperation::RelationValue(op)) = Row::decode(compare, context)? else {
            return None;
        };
        if op.relation != NumberRelation::LessThan
            || op.left.register_index()? != index
            || op.right.register_index()? != destination
            || compare.writes_current_this()
            || body.before[test].as_ref()?.effect.is_some()
        {
            return None;
        }
        if !fused {
            Self::returned(body, code, context, test + 1, op.destination)?;
        }
        Some(self)
    }

    fn returned(body: &Solved, code: &[WideInstruction], context: DecodeContext<'_>,
                pc: usize, destination: Register) -> Option<()> {
        let ret = *code.get(pc)?;
        let Row::Return { source } = Row::decode(ret, context)? else { return None };
        (!ret.returns_no_values() && source == destination && body.before[pc].as_ref()?.effect.is_none())
            .then_some(())
    }
}

/// An idempotent write to the callback's private parameter cell. Its source
/// must survive the loop unchanged (checked by Proof::private).
#[derive(Clone, Copy)]
pub(super) struct Supply {
    pub(super) at: usize,
    pub(super) source: Register,
}

impl Proof<'_> {
    pub(super) fn direct(&self, body: &Solved, pc: usize, visible: Register) -> Option<Guard> {
        let branch = pc.checked_sub(1)?;
        let Row::JumpIf { register, taken: false, .. } = self.row(branch)? else { return None };
        if self.source.code[branch].jump_target() as usize != pc + 1 {
            return None;
        }
        let at = branch.checked_sub(1)?;
        let before = body.before[at].as_ref()?;
        let Effect::Direct(target) = before.effect? else { return None };
        let predicate = self.predicates.get(target as usize).copied()??;
        let call = Invocation::of(self.source.code[at], self.context)?;
        if call.forwards
            || call.constructs()
            || call.returns
            || call.result != register
            || !matches!(call.callee, Callee::Register(_))
            || before.arguments.is_some() != matches!(predicate, Predicate::Bound { .. })
        {
            return None;
        }
        let (head, read) = self.arguments(body, at, call, visible, predicate)?;
        let head = self.callee_copy(head, call.callee).unwrap_or(head);
        Some(Guard { head, register, read: Some(read) })
    }

    fn callee_copy(&self, head: usize, callee: Callee) -> Option<usize> {
        let Callee::Register(callee) = callee else { return None };
        let prev = head.checked_sub(1)?;
        matches!(self.row(prev)?, Row::Move { destination, .. }
            | Row::LoadEnvLocal { destination, .. } if destination == callee).then_some(prev)
    }

    fn arguments(&self, body: &Solved, at: usize, call: Invocation, visible: Register,
                 predicate: Predicate) -> Option<(usize, Read)> {
        let mut args = call.arguments.registers(&self.program.method_arguments);
        let first = args.next()?;
        let (head, range, supply) = match predicate {
            Predicate::Captured(limit) => {
                let add = at.checked_sub(1)?;
                (add, self.shifted(body, add, first, visible, limit)?, None)
            }
            Predicate::Field(range) | Predicate::Bound { range, .. } => {
                let index = args.next()?;
                if first == index { return None }
                let start = self.copies(at, first, index, visible)?;
                let supply = match predicate {
                    Predicate::Bound { slot, site, .. } => {
                        Some(self.supply(body, start, first, slot, site, (at, index))?)
                    }
                    _ => None,
                };
                (start, range, supply)
            }
        };
        if args.next().is_some() { return None }
        Some((head, Read::callback(at, range, supply)))
    }

    fn supply(
        &self,
        body: &Solved,
        at: usize,
        receiver: Register,
        slot: u16,
        site: Site,
        (call, index): (usize, Register),
    ) -> Option<Supply> {
        let forwarded = body.before[call].as_ref()?.arguments?;
        if !forwarded.registers(&self.program.method_arguments).eq([index]) { return None }
        let Row::Move { destination, source } = self.row(at)? else { return None };
        let row = body.before[at].as_ref()?;
        let Effect::Environment { slot: cell, value, write: true } = row.effect? else { return None };
        (destination == receiver
            && cell == slot
            && views::single(self.stage, value)? == site
            && views::single(self.stage, row.slots[source.index()])? == site)
            .then_some(Supply { at, source })
    }

    fn copies(&self, mut head: usize, receiver: Register, mut origin: Register, visible: Register) -> Option<usize> {
        while let Some(prev) = head.checked_sub(1) {
            let Some(Row::Move { destination, source }) = self.row(prev) else { break };
            if destination == origin { origin = source }
            head = prev;
            if origin == visible && destination == receiver { break }
        }
        (origin == visible).then_some(head)
    }

    /// Pull a strict comparison back through an exact addition. Both operands
    /// are integers even when the language represents their sum as binary64.
    fn shifted(
        &self,
        body: &Solved,
        pc: usize,
        argument: Register,
        visible: Register,
        limit: i32,
    ) -> Option<IntRange> {
        let Row::Number(NumberOperation::Arithmetic(add)) = self.row(pc)? else { return None };
        if add.operation != crate::vm::operations::NumberArithmetic::Add
            || add.destination != argument || add.left.register_index()? != visible
        { return None }
        let slots = &body.before[pc].as_ref()?.slots;
        let index = slots[visible.index()].ty.int_range()?;
        let offset = slots[add.right.register_index()?.index()].ty.int_range()?;
        if !offset.fits_int32() || !index.checked_add(offset)?.fits_int32() { return None }
        IntRange::singleton(limit).subtract(offset)
    }
}

impl Read {
    fn callback(at: usize, mut range: IntRange, supply: Option<Supply>) -> Self {
        // Keep one write to the captured cell on every nonempty loop.
        if supply.is_some() { range.max = range.max.max(1) }
        Self { at, range, supply }
    }
}
