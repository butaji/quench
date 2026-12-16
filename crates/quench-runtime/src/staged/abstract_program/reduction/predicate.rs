//! A direct call can carry a guard interval across an activation. Prove
//! the callee independently, then substitute only register copies at the
//! call edge. The projected body still executes the original call.
use super::*;
use crate::bytecode::unfold;
use crate::staged::{Invocation, Callee};

#[derive(Clone, Copy)]
pub(super) struct Predicate(IntRange);

impl Predicate {
    pub(super) fn prove(stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>,
                        solution: &Solution, body: &Solved) -> Option<Self> {
        let f = program.function(body.source as usize);
        if f.rest || f.params != 2 || f.arguments_slot.is_some() || !f.handlers.is_empty()
            || f.kind.is_async() || f.kind.is_generator() || !body.edge_checks.is_empty()
        { return None }
        let homes = unfold::parameter_homes(f);
        let &[(0, receiver), (1, index)] = homes.as_slice() else { return None };
        let code = &solution.bodies[body.source as usize].as_ref()?.code;
        let first = *code.first()?;
        let Row::GetField { base, destination, .. } = Row::decode(first, context)? else { return None };
        if first.returns_from_frame() || first.writes_current_this() || base.register_index()? != receiver
            || destination == index || receiver == index
        { return None }
        let (compare, fused) = code.get(1)?.split_return();
        let Row::Number(NumberOperation::RelationValue(op)) = Row::decode(compare, context)? else {
            return None;
        };
        if op.relation != NumberRelation::LessThan || op.left.register_index()? != index
            || op.right.register_index()? != destination || compare.writes_current_this()
            || body.before[1].as_ref()?.effect.is_some()
            || !body.before[1].as_ref()?.slots[index.index()].ty.is_int32()
        { return None }
        if !fused {
            let ret = *code.get(2)?;
            let Row::Return { source } = Row::decode(ret, context)? else { return None };
            if ret.returns_no_values() || source != op.destination || body.before[2].as_ref()?.effect.is_some() {
                return None;
            }
        }
        Some(Self(data_range(stage, body, 0, destination)?))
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
        let Predicate(range) = self.predicates.get(target as usize).copied()??;
        let call = Invocation::of(self.source.code[at], self.context)?;
        if call.forwards || call.constructs() || call.returns || call.result != register
            || !matches!(call.callee, Callee::Register(_)) || before.arguments.is_some()
        { return None }
        let mut args = call.arguments.registers(&self.program.method_arguments);
        let receiver = args.next()?;
        let index = args.next()?;
        if args.next().is_some() || receiver == index { return None }
        let mut head = at;
        let mut origin = index;
        while let Some(prev) = head.checked_sub(1) {
            let Some(Row::Move { destination, source }) = self.row(prev) else { break };
            if destination == origin { origin = source }
            head = prev;
            if origin == visible && destination == receiver { break }
        }
        // A register call can also copy its callee before the arguments.
        if let (Callee::Register(callee), Some(prev)) = (call.callee, head.checked_sub(1)) {
            if matches!(self.row(prev), Some(Row::Move { destination, .. }
                | Row::LoadEnvLocal { destination, .. }) if destination == callee) {
                head = prev;
            }
        }
        (origin == visible).then_some(Guard { head, register, read: Some((at, range)) })
    }
}
