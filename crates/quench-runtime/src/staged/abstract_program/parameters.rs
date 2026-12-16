//! Resolve the homes of lexical parameters after the call and binding fixpoint.
//! A private load can start in its destination. A shared cell may carry a
//! receiver across activations only when every entry supplies the same object.
use super::{Abstract, DecodeContext, Effect, ResidualProgram, Slot, Solution, Solved, views};
use crate::bytecode::{WideInstruction, unfold};
use crate::compile::liveness::{RegisterSet, transfer};
use crate::staged::abstract_bindings::{Binding, ParameterHome};
use crate::staged::abstract_objects::Position;
use crate::staged::{Invocation, Operation};

type Row = Operation<(), ()>;
type Point = (usize, usize);

struct Parameter {
    owner: u32,
    slot: u16,
    value: Slot,
}

#[derive(Default)]
struct Uses {
    locals: Vec<Point>,
    captures: Vec<Point>,
    rejected: bool,
}

#[derive(Default)]
struct Owner {
    bodies: usize,
    calls: Vec<Point>,
    slots: std::collections::BTreeMap<u16, Uses>,
}

impl Solution {
    pub(super) fn placed(mut self, stage: &mut Abstract, set: &super::ProgramSet<'_>) -> Self {
        if (stage.bare.is_some() || stage.host_names.is_some()) && set.programs().count() == 1 {
            let entry = self.entry as u32;
            let (program, _) = set.function(entry);
            place(stage, program, set.context(entry), &mut self);
            super::tails::compose(stage, program, set.context(entry), &mut self);
        }
        self
    }
}

#[cold]
fn place(
    stage: &mut Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, s: &mut Solution,
) {
    if !stage.closed() || stage.escaped() || stage.bindings_escaped() {
        return;
    }
    let mut owners: Vec<_> = program.functions.iter().map(|_| Owner::default()).collect();
    for (index, body) in s.solved.iter().enumerate() {
        let Some(body) = body else { continue };
        owners[body.source as usize].bodies += 1;
        let Some(source) = &s.bodies[body.source as usize] else { return };
        for (pc, row) in body.before.iter().enumerate() {
            let Some(row) = row else { continue };
            let point = (index, pc);
            if let Some(Effect::Direct(target)) = row.effect {
                let Some(callee) = &s.solved[target as usize] else { return };
                owners[callee.source as usize].calls.push(point);
            }
            let ins = source.code[pc];
            let op = Row::decode(ins, ctx);
            observe(stage, &mut owners, body.source, point, ins, op);
        }
    }
    for (id, owner) in owners.into_iter().enumerate() {
        if id != s.entry && owner.bodies == 1 && !owner.calls.is_empty() && !stage.objects.callbacks.contains(id) {
            owner.resolve(id as u32, stage, program, ctx, s);
        }
    }
}

fn observe(
    stage: &Abstract, owners: &mut [Owner], source: u32, at: Point, ins: WideInstruction, op: Option<Row>,
) {
    let locals = &mut owners[source as usize].slots;
    match op {
        Some(Row::LoadEnvLocal { slot, .. } | Row::LoadLocalPlain { slot, .. }) => locals.entry(slot).or_default().locals.push(at),
        Some(Row::StoreEnvLocal { slot, .. }) => locals.entry(slot).or_default().rejected = true,
        Some(Row::LoadCapture { slot, depth, .. } | Row::StoreCapture { slot, depth, .. }) => {
            if let Some(owner) = stage.capture_owner(source, depth) {
                let uses = owners[owner as usize].slots.entry(slot).or_default();
                uses.captures.push(at);
                uses.rejected |= matches!(op, Some(Row::StoreCapture { .. }));
            }
        }
        _ => {
            for slot in ins.addressed_local_slots() {
                locals.entry(slot).or_default().rejected = true;
            }
        }
    }
}

impl Owner {
    fn resolve(
        self, owner: u32, stage: &mut Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, s: &mut Solution,
    ) {
        let function = program.function(owner as usize);
        if function.rest || function.arguments_slot.is_some() || !function.handlers.is_empty() {
            return;
        }
        let homes = unfold::parameter_homes(function);
        for (slot, uses) in self.slots {
            if uses.rejected || slot >= function.params || homes.iter().any(|&(p, _)| p == slot)
                || stage.parameter_constant(owner, slot).is_some()
            {
                continue;
            }
            let Some(value) = stage.captured_parameter(owner, slot) else { continue };
            let parameter = Parameter { owner, slot, value };
            let home = if uses.captures.is_empty() {
                parameter.register(program, ctx, s, uses)
            } else {
                parameter.cell(stage, program, ctx, s, uses, &self.calls)
            };
            if let Some(home) = home {
                stage.bindings_mut().homes.insert((owner, slot), home);
            }
        }
    }
}

impl Parameter {
    /// The initial straight-line prefix neither reads nor defines this
    /// register. No other use of the binding can need an environment cell.
    fn register(
        &self, program: &ResidualProgram, ctx: DecodeContext<'_>, s: &mut Solution, uses: Uses,
    ) -> Option<ParameterHome> {
        let &[(index, pc)] = uses.locals.as_slice() else { return None };
        let function = program.function(self.owner as usize);
        let source = s.bodies[self.owner as usize].as_ref()?;
        let body = s.solved[index].as_mut()?;
        let (Row::LoadEnvLocal { destination, .. } | Row::LoadLocalPlain { destination, .. }) = Row::decode(source.code[pc], ctx)? else { return None };
        if !self.value.ty.is_int32() || u32::from(function.registers) > RegisterSet::BITS
            || function.undefined_register == Some(destination)
            || source.blocks.targets.iter().any(|edges| edges.contains(&0))
            || source.blocks.block_of[pc] != 0 || source.code[pc].returns_from_frame()
            || body.before[pc].as_ref()?.effect.is_some()
            || unfold::parameter_homes(function).iter().any(|&(_, r)| r == destination)
        {
            return None;
        }
        for &ins in &source.code[..pc] {
            let (r, w) = transfer(ins, program, &program.field_sites, &program.superinstructions);
            if (r | w).contains(destination.index()) {
                return None;
            }
        }
        for row in body.before[..=pc].iter_mut().flatten() {
            row.slots[destination.index()] = self.value;
        }
        body.before[pc].as_mut()?.effect = Some(Effect::Virtual);
        Some(ParameterHome::Register(destination))
    }

    /// Store the incoming record as part of its argument copy. The copy
    /// retains its result. Re-entry cannot change the identity in the cell.
    fn cell(
        &self, stage: &mut Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>,
        s: &mut Solution, uses: Uses, calls: &[Point],
    ) -> Option<ParameterHome> {
        let site = views::single(stage, self.value)?;
        let Position::Allocation(owner, pc) = stage.sites[site as usize].0 else { return None };
        stage.entry_edge((owner, pc))?;
        if stage.objects.released.contains(site as usize) {
            return None;
        }
        for &(index, at) in uses.locals.iter().chain(&uses.captures) {
            let body = s.solved[index].as_ref()?;
            let ins = s.bodies[body.source as usize].as_ref()?.code[at];
            if !matches!(Row::decode(ins, ctx)?, Row::LoadEnvLocal { .. } | Row::LoadCapture { .. })
                || !matches!(body.before[at].as_ref()?.effect, None | Some(Effect::Environment { write: false, .. }))
            {
                return None;
            }
        }
        let copies = calls.iter().map(|&(index, pc)| {
            let body = s.solved[index].as_ref()?;
            let code = &s.bodies[body.source as usize].as_ref()?.code;
            let at = self.copy(stage, program, ctx, body, code, pc)?;
            Some((index, at))
        }).collect::<Option<Vec<_>>>()?;
        let binding = Binding::Slot { owner: self.owner, slot: self.slot };
        let slot = stage.binding_address(binding)?;
        let loads = uses.locals.into_iter().chain(uses.captures);
        for ((index, at), write) in copies.into_iter().map(|p| (p, true)).chain(loads.map(|p| (p, false))) {
            let row = s.solved[index].as_mut().unwrap().before[at].as_mut().unwrap();
            row.effect = Some(Effect::Environment { slot, value: self.value, write });
        }
        Some(ParameterHome::Cell)
    }

    fn copy(
        &self, stage: &Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, body: &Solved,
        code: &[WideInstruction], pc: usize,
    ) -> Option<usize> {
        let call = Invocation::of(code[pc], ctx)?;
        let before = body.before[pc].as_ref()?;
        if call.forwards || call.constructs() || before.arguments.is_some() {
            return None;
        }
        let arg = call.arguments.registers(&program.method_arguments).nth(self.slot as usize)?;
        let site = views::single(stage, self.value)?;
        if views::single(stage, before.slots[arg.index()])? != site {
            return None;
        }
        for at in (0..pc).rev() {
            if body.leaders.contains(at + 1) {
                break;
            }
            let Row::Move { destination, source } = Row::decode(code[at], ctx)? else { break };
            if destination == arg {
                let row = body.before[at].as_ref()?;
                return (row.effect.is_none() && views::single(stage, row.slots[source.index()])? == site)
                    .then_some(at);
            }
        }
        None
    }
}
