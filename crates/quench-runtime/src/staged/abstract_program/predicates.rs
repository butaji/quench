//! A private single-result function observed only through truth tests or discarded results
//! can represent its explicit nil exits by false. Never change the calls.
use super::{Abstract, Body, Count, DecodeContext, Effect, ResidualProgram, Slot, Solution, Solved, Type};
use crate::bytecode::Register;
use crate::staged::{Invocation, Operation};
use crate::typed_ir::Lattice;
use crate::{Value, ValueType};

type Row = Operation<(), ()>;
const BOOLEAN: Type = Type::language(ValueType::Boolean);

impl Body<'_> {
    /// The jump is the sole reader of the preceding definition.
    pub(super) fn branch_only(
        &self, program: &ResidualProgram, body: &Solved, pc: usize, dst: Register,
    ) -> Option<()> {
        let row = body.before.get(pc)?.as_ref()?;
        let Row::JumpIf { register, .. } = Row::decode(self.code[pc], DecodeContext::EMPTY)? else {
            return None;
        };
        if register != dst || body.leaders.contains(pc) || row.effect.is_some() {
            return None;
        }
        let blocks = &self.blocks;
        for &next in &blocks.targets[blocks.block_of[pc]] {
            if !self.dead_at(program, body.source, blocks.ranges[next].start, dst) {
                return None;
            }
        }
        Some(())
    }
}

struct Predicate {
    exits: Vec<(usize, Register)>,
    uses: Vec<(usize, usize, Register)>,
}

#[cold]
pub(super) fn reduce(
    stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>, solution: &mut Solution,
) {
    if !stage.closed() || !stage.typed_keys() || stage.bare.is_none() || stage.escaped() {
        return;
    }
    for index in 0..solution.solved.len() {
        let Some(body) = &solution.solved[index] else { continue };
        if index == solution.entry || body.count != Count::One
            || body.returned.ty != BOOLEAN.join(Type::UNDEFINED)
            || stage.objects.callbacks.contains(body.source as usize)
        {
            continue;
        }
        if let Some(proof) = Predicate::prove(program, context, solution, index, body) {
            proof.apply(solution, index);
        }
    }
}

impl Predicate {
    fn prove(
        program: &ResidualProgram, context: DecodeContext<'_>, solution: &Solution,
        index: usize, body: &Solved,
    ) -> Option<Self> {
        let code = &solution.bodies[body.source as usize].as_ref()?.code;
        let mut exits = Vec::new();
        for (pc, row) in body.before.iter().enumerate() {
            let Some(row) = row else { continue };
            let ins = code[pc];
            if ins.returns_from_frame() || ins.returns_no_values() {
                return None;
            }
            let Some(Row::Return { source }) = Row::decode(ins, context) else { continue };
            let ty = row.slots[source.index()].ty;
            if ty == BOOLEAN {
                continue;
            }
            if ty != Type::UNDEFINED || body.leaders.contains(pc) || pc == 0 {
                return None;
            }
            let Row::LoadConst { destination, constant } = Row::decode(code[pc - 1], context)? else {
                return None;
            };
            if destination != source || constant.immediate()? != Value::UNDEFINED
                || body.before[pc - 1].as_ref()?.effect.is_some() || code[pc - 1].writes_current_this()
            {
                return None;
            }
            exits.push((pc, source));
        }
        let mut proof = Self { exits, uses: Vec::new() };
        for &caller in &solution.callers[index] {
            proof.caller(program, context, solution, index as u32, caller as usize)?;
        }
        (!proof.exits.is_empty() && !proof.uses.is_empty()).then_some(proof)
    }

    fn caller(
        &mut self, program: &ResidualProgram, context: DecodeContext<'_>, solution: &Solution,
        target: u32, caller: usize,
    ) -> Option<()> {
        let body = solution.solved[caller].as_ref()?;
        let source = solution.bodies[body.source as usize].as_ref()?;
        let start = self.uses.len();
        for (pc, row) in body.before.iter().enumerate() {
            let Some(row) = row else { continue };
            match row.effect {
                Some(Effect::Direct(id)) if id == target => {}
                Some(Effect::PendingCall | Effect::Callee(_) | Effect::Super(_)) => return None,
                _ => continue,
            }
            let ins = source.code[pc];
            let site = Invocation::of(ins, context)?;
            if site.returns || site.forwards || ins.writes_current_this() {
                return None;
            }
            if body.before.get(pc + 1)?.is_none() || body.leaders.contains(pc + 1) {
                return None;
            }
            if !source.dead_at(program, body.source, pc + 1, site.result) {
                source.branch_only(program, body, pc + 1, site.result)?;
            }
            self.uses.push((caller, pc + 1, site.result));
        }
        (self.uses.len() > start).then_some(())
    }

    fn apply(self, solution: &mut Solution, index: usize) {
        let body = solution.solved[index].as_mut().unwrap();
        let boolean = Slot::of_type(BOOLEAN);
        body.returned = boolean;
        body.exits.normal = Some(boolean);
        for (pc, reg) in self.exits {
            body.before[pc - 1].as_mut().unwrap().effect = Some(Effect::Constant(Value::boolean(false)));
            body.before[pc].as_mut().unwrap().slots[reg.index()] = boolean;
        }
        for (caller, pc, reg) in self.uses {
            let row = solution.solved[caller].as_mut().unwrap().before[pc].as_mut().unwrap();
            row.slots[reg.index()] = boolean;
        }
    }
}
