//! A direct call can carry a guard interval across an activation. Prove
//! the callee independently, then substitute proved argument origins at the
//! call edge. The projected body still executes the original call.
use super::*;
use crate::bytecode::unfold;
use crate::staged::{Invocation, Callee};

#[derive(Clone, Copy)]
pub(super) enum Predicate {
    Field(IntRange),
    Captured(i32),
}

impl Predicate {
    pub(super) fn prove(stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>,
                        solution: &Solution, body: &Solved) -> Option<Self> {
        let f = program.function(body.source as usize);
        if f.rest || !(1..=2).contains(&f.params) || f.arguments_slot.is_some() || !f.handlers.is_empty()
            || f.kind.is_async() || f.kind.is_generator() || !body.edge_checks.is_empty()
        { return None }
        let homes = unfold::parameter_homes(f);
        let code = &solution.bodies[body.source as usize].as_ref()?.code;
        let first = *code.first()?;
        if first.returns_from_frame() || first.writes_current_this() { return None }
        let (predicate, index, destination) = match (homes.as_slice(), Row::decode(first, context)?) {
            ([(0, receiver), (1, index)], Row::GetField { base, destination, .. })
                if base.register_index()? == *receiver && receiver != index =>
                (Self::Field(data_range(stage, body, 0, destination)?), *index, destination),
            ([(0, index)], Row::LoadCapture { destination, .. }) => {
                let Effect::Constant(limit) = body.before[0].as_ref()?.effect? else { return None };
                (Self::Captured(limit.as_int()?), *index, destination)
            }
            _ => return None,
        };
        let argument = body.before.get(1)?.as_ref()?.slots[index.index()].ty;
        if index == destination || !(argument.is_int32() || argument == crate::typed_ir::Type::NUMBER) {
            return None;
        }
        let (compare, fused) = code.get(1)?.split_return();
        let Row::Number(NumberOperation::RelationValue(op)) = Row::decode(compare, context)? else {
            return None;
        };
        if op.relation != NumberRelation::LessThan || op.left.register_index()? != index
            || op.right.register_index()? != destination || compare.writes_current_this()
            || body.before[1].as_ref()?.effect.is_some()
        { return None }
        if !fused {
            let ret = *code.get(2)?;
            let Row::Return { source } = Row::decode(ret, context)? else { return None };
            if ret.returns_no_values() || source != op.destination || body.before[2].as_ref()?.effect.is_some() {
                return None;
            }
        }
        Some(predicate)
    }
}

impl Proof<'_> {
    pub(super) fn direct(&self, body: &Solved, pc: usize, visible: Register) -> Option<Guard> {
        let branch = pc.checked_sub(1)?;
        let Row::JumpIf { register, taken: false, .. } = self.row(branch)? else { return None };
        if self.source.code[branch].jump_target() as usize != pc + 1 { return None }
        let at = branch.checked_sub(1)?;
        let before = body.before[at].as_ref()?;
        let Effect::Direct(target) = before.effect? else { return None };
        let predicate = self.predicates.get(target as usize).copied()??;
        let call = Invocation::of(self.source.code[at], self.context)?;
        if call.forwards || call.constructs() || call.returns || call.result != register
            || !matches!(call.callee, Callee::Register(_)) || before.arguments.is_some()
        { return None }
        let mut args = call.arguments.registers(&self.program.method_arguments);
        let first = args.next()?;
        let (mut head, range) = match predicate {
            Predicate::Field(range) => {
                let index = args.next()?;
                if first == index { return None }
                (self.copies(at, first, index, visible)?, range)
            }
            Predicate::Captured(limit) => {
                let add = at.checked_sub(1)?;
                (add, self.shifted(body, add, first, visible, limit)?)
            }
        };
        if args.next().is_some() { return None }
        // A register call can also copy its callee before the arguments.
        if let (Callee::Register(callee), Some(prev)) = (call.callee, head.checked_sub(1)) {
            if matches!(self.row(prev), Some(Row::Move { destination, .. }
                | Row::LoadEnvLocal { destination, .. }) if destination == callee) {
                head = prev;
            }
        }
        Some(Guard { head, register, read: Some((at, range)) })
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
    fn shifted(&self, body: &Solved, pc: usize, argument: Register, visible: Register, limit: i32) -> Option<IntRange> {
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
