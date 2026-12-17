//! A protected evaluation can have a known primary result even when
//! its exception payload is dynamic. Elide it only when all its steps
//! are quiet and the consumer can do without the result window.
use super::*;
use crate::bytecode::{FieldLookup, Op, Register, WideInstruction};
use crate::staged::abstract_stage::Site;
use crate::staged::abstract_frame::Snapshot;
use crate::staged::abstract_frame::{Access, TextPart};
use crate::staged::abstract_host::HostObject;
use crate::{Value, ValueType};

fn plain_read(stage: &Abstract, base: Slot) -> bool {
    let Some(site) = views::single(stage, base) else {
        return false;
    };
    (stage.typed_table(site) || matches!(stage.host_value(base), Some(HostObject::Globals)))
        && !stage.objects.links.contains_key(&site)
        && !stage.objects.released.contains(site as usize)
}

/// No back edge, user conversion, write, callback or nested handler may
/// intervene before the raise. Uncertain paths keep the original call.
fn raises(stage: &Abstract, program: &ResidualProgram, body: &Solved) -> bool {
    let function = program.function(body.source as usize);
    if !function.handlers.is_empty() || body.exits.normal.is_some() {
        return false;
    }
    for (pc, row) in body.before.iter().enumerate() {
        let Some(row) = row else { return false };
        match row.effect {
            None if function.instruction_at(pc).op() == Op::LoadConst => {}
            None if function.instruction_at(pc).op() == Op::Throw => return true,
            Some(Effect::Environment { write: false, .. } | Effect::Branch(false)) => {}
            Some(Effect::Field {
                access: Access::Read(..),
                base,
                ..
            }) if plain_read(stage, base) => {}
            Some(Effect::Concatenate([TextPart::Text(_), TextPart::Text(_)])) => {}
            Some(Effect::Abrupt(_)) => return true,
            _ => return false,
        }
    }
    false
}

/// Follow only the handler edge of a definitely throwing call. The
/// ordinary interpreter solver supplies both the target and the returned
/// value. The proof here establishes that no other effect survives.
fn protected(
    stage: &Abstract,
    program: &ResidualProgram,
    solution: &Solution,
    body: &Solved,
) -> Option<Value> {
    if body.returned.ty != Type::language(ValueType::Boolean)
        || !matches!(body.count, Count::One | Count::Multiple(_))
    {
        return None;
    }
    let function = program.function(body.source as usize);
    if function.kind.is_async() || function.kind.is_generator() || function.handlers.is_empty() {
        return None;
    }
    let mut pc = 0;
    let mut caught = false;
    loop {
        let row = body.before.get(pc)?.as_ref()?;
        let ins = function.instruction_at(pc);
        match (ins.op(), row.effect) {
            (Op::LoadLocal | Op::LoadConst, None) => pc += 1,
            (Op::LoadName, None) if matches!(body.count, Count::Multiple(_)) => pc += 1,
            (Op::LoadCapture | Op::LoadEnvLocal, Some(Effect::Environment { write: false, .. })) => pc += 1,
            (Op::CallArray | Op::Call, Some(Effect::Direct(target))) if !caught => {
                let callee = solution.solved.get(target as usize)?.as_ref()?;
                if !raises(stage, program, callee) {
                    return None;
                }
                pc = function.handler_at(pc as u32)?.target as usize;
                caught = true;
            }
            (Op::Return, None) if caught && body.count == Count::One => {
                return body.returned.presence().known().map(Value::boolean);
            }
            (Op::Call, Some(Effect::ReturnWindow { .. })) if caught && ins.returns_from_frame() => {
                return body.returned.presence().known().map(Value::boolean);
            }
            _ => return None,
        }
    }
}

const CALL_AND_TAKE: usize = 2;
const WITH_STORE: usize = CALL_AND_TAKE + 1;

fn plain_call(ins: crate::bytecode::WideInstruction) -> bool {
    ins.op() == Op::Call && !ins.returns_from_frame()
}

/// How the adjacent consumer survives removal of the producer's result window.
enum Payload {
    /// A single return has no payload. A constant extra result already
    /// has its own row, which stays in place along with all its readers.
    Independent,
    /// Only an eliminated store read this temporary.
    Unread(Register),
}

#[cold]
fn payload(
    stage: &Abstract,
    program: &ResidualProgram,
    body: &Solved,
    source: &Body<'_>,
    pc: usize,
    count: Count,
) -> Option<Payload> {
    if count == Count::One {
        return plain_call(source.code[pc]).then_some(Payload::Independent);
    }
    let [call, take] = source.code.get(pc..pc + CALL_AND_TAKE)? else { return None };
    if !plain_call(*call) || !plain_call(*take) || body.leaders.contains(pc + 1) {
        return None;
    }
    let consumer = body.before[pc + 1].as_ref()?;
    let result = match consumer.effect? {
        Effect::Literal(_) | Effect::Constant(_) => {
            let site = crate::staged::Invocation::of(*take, DecodeContext::of(program))?;
            site.first_extra(stage, |reg| consumer.slots[reg.index()])?;
            return Some(Payload::Independent);
        }
        Effect::TakeFirst(result) => result,
        _ => return None,
    };
    let store = source.code.get(pc + CALL_AND_TAKE)?;
    let write = body.before[pc + CALL_AND_TAKE].as_ref()?;
    if store.op() != Op::StoreEnvLocal
        || !matches!(write.effect, Some(Effect::Virtual))
        || body.leaders.contains(pc + CALL_AND_TAKE)
    {
        return None;
    }
    (result == store.register_a() && source.dead_at(program, body.source, pc + WITH_STORE, result))
        .then_some(Payload::Unread(result))
}

#[cold]
pub(super) fn discard(stage: &Abstract, program: &ResidualProgram, solution: &mut Solution) {
    let mut proved = Vec::new();
    for (index, body) in solution.solved.iter().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = solution.bodies[body.source as usize].as_ref() else {
            continue;
        };
        for (pc, row) in body.before.iter().enumerate() {
            if let Some(Effect::Direct(target)) = row.as_ref().and_then(|r| r.effect)
                && let Some(callee) = &solution.solved[target as usize]
                && let Some(value) = protected(stage, program, solution, callee)
                && let Some(observation) = payload(stage, program, body, source, pc, callee.count)
            {
                proved.push((index, pc, value, observation));
            }
        }
    }
    if proved.is_empty() {
        return;
    }
    for (index, pc, value, observation) in proved {
        let Some(body) = &mut solution.solved[index] else {
            continue;
        };
        let Some(call) = &mut body.before[pc] else { continue };
        call.effect = Some(Effect::Constant(value));
        if let Payload::Unread(temp) = observation
            && let [Some(take), Some(store)] = &mut body.before[pc + 1..pc + WITH_STORE]
        {
            take.effect = Some(Effect::Virtual);
            // The eliminated row defines no word. Its only use disappeared.
            store.slots[(temp).index()] = Slot::UNSET;
        }
    }
    solution.retain_called(stage);
}

/// The only identity that leaves this straight-line call is its fresh result.
/// The caller must separately prove that the result has no remaining uses.
pub(super) enum PrivateResult {
    Builder,
    Literal(Site),
    Constructed(receivers::Initializer),
}

impl PrivateResult {
    pub(super) fn prove(
        stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>, body: &Solved, quiet: &quiet::Quiet<'_>,
    ) -> Option<Self> {
        if stage.bare.is_none() {
            return receivers::Initializer::prove(stage, program, body, quiet).map(Self::Constructed);
        }
        if !tails::transparent(program, body) || body.exits.abrupt.is_some() {
            return None;
        }
        let (_, site) = Self::literal_exit(stage, program, context, body, quiet, 0)?;
        Some(Self::Literal(site))
    }

    fn allocates(stage: &Abstract, body: &Solved, site: Site, pc: usize, ins: WideInstruction) -> Option<bool> {
        if body.allocation_pc(stage, site) == Some(pc as u32) { return Some(true) }
        quiet::literal(stage, body, pc, ins)?;
        Some(false)
    }

    /// Scanning from entry proves the whole producer quiet. A suffix
    /// starting at the allocation only proves the returned identity.
    pub(super) fn literal_exit(
        stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>, body: &Solved,
        quiet: &quiet::Quiet<'_>, start: usize,
    ) -> Option<(usize, Site)> {
        let site = views::single(stage, body.returned)?;
        stage.private_fields(site)?;
        let function = program.function(body.source as usize);
        let mut fresh = BitSet::new(usize::from(function.registers));
        for (pc, before) in body.before.iter().enumerate().skip(start) {
            let Some(row) = before else { continue };
            let ins = function.instruction_at(pc);
            if quiet.admits(pc, ins, row) {
                if let Some(reg) = ins.defined_register() { fresh.remove(reg.index()); }
                continue;
            }
            if ins.op() == Op::Return || ins.returns_from_frame() {
                let result = quiet_return(stage, context, ins, row)?;
                return fresh.contains(result.index()).then_some((pc, site));
            }
            let dest = ins.defined_register()?.index();
            let own = if matches!(ins.op(), Op::MakeObjectLiteral | Op::MakeObject2) && row.effect.is_none() {
                Self::allocates(stage, body, site, pc, ins)?
            } else {
                quiet_step(stage, ins, row.effect, site, &fresh)?
            };
            if own {
                fresh.insert(dest);
            } else {
                fresh.remove(dest);
            }
        }
        None
    }
}

/// Only an alias of this activation's fresh record can absorb a descriptor
/// install. In particular an install on a parameter is a visible mutation.
fn quiet_return(
    stage: &Abstract, context: DecodeContext<'_>, ins: WideInstruction, row: &Snapshot,
) -> Option<Register> {
    use crate::staged::host_rows::HostRow;
    if ins.op() == Op::Return {
        return row.effect.is_none().then(|| ins.register_a());
    }
    let Effect::Alias(source) = row.effect? else { return None };
    let callee = closed::register_call(crate::staged::Invocation::of(ins, context)?)?;
    let target = row.slots[callee.index()];
    (stage.prototype_setter(target) || matches!(stage.host_value(target),
        Some(HostObject::Operation(_, HostRow::SetDescriptor { .. })))).then_some(source)
}

/// Track fresh copies by definition, since a parameter may hold an older
/// instance of the same allocation site. An unclassified row stops the proof.
fn quiet_step(
    stage: &Abstract, ins: WideInstruction, effect: Option<Effect>, site: Site, fresh: &BitSet,
) -> Option<bool> {
    match (ins.op(), effect) {
        (Op::Move, None) => Some(fresh.contains(ins.register_b().index())),
        (Op::LoadConst, None)
        | (Op::LoadCapture | Op::LoadEnvLocal, Some(Effect::Environment { write: false, .. })) => Some(false),
        (Op::GetField, Some(Effect::Field { base, access: Access::Read(..), .. }))
            if plain_read(stage, base) => Some(false),
        (Op::MakeObjectLiteral, Some(Effect::EmptyRecord(id))) => {
            stage.private_literal(id)?;
            Some(id == site)
        }
        _ => None,
    }
}

const CALL_AND_READ: usize = 2;

#[cold]
pub(super) fn discard_private(
    stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>, solution: &mut Solution,
) {
    let quiet = quiet::Quiet::new(stage, program, context, &solution.solved);
    let results = PrivateResult::summaries(stage, program, context, &solution.solved, &quiet);
    if results.iter().all(Option::is_none) { return }
    let mut changed = false;
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for pc in (0..source.code.len().saturating_sub(1)).rev() {
            let Some(Effect::Direct(target)) = body.before[pc].as_ref().and_then(|r| r.effect)
            else { continue };
            let Some(result) = &results[target as usize] else { continue };
            let at = (index, pc);
            changed |= result.retire(stage, &mut solution.readers, (program, source), body, at).is_some();
        }
    }
    if changed {
        solution.retain_called(stage);
    }
}

impl PrivateResult {
    #[cold]
    pub(super) fn summaries(
        stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>, solved: &[Option<Solved>],
        quiet: &quiet::Quiet<'_>,
    ) -> Vec<Option<Self>> {
        solved.iter().enumerate().map(|(id, body)| {
            if quiet.builds(id) { return Some(Self::Builder) }
            Self::prove(stage, program, context, body.as_ref()?, quiet)
        }).collect()
    }

    fn retire(
        &self, stage: &Abstract, readers: &mut Readers, (program, source): (&ResidualProgram, &Body<'_>), body: &mut Solved,
        (index, pc): (usize, usize),
    ) -> Option<()> {
        if self.discard_store_input(stage, program, source, body, pc).is_some() {
            return Some(());
        }
        let reg = self.unused(stage, program, source, body, pc, &source.code[pc..])?;
        if let Self::Constructed(receiver) = self {
            let read = body.before[pc + 1].as_ref()?;
            let (slot, parent, atom) = receiver.read(stage, body.source, pc, reg, read)?;
            let effect = if let Some(value) = scalarize::scalar_value(slot) {
                Effect::Constant(value)
            } else {
                nested::consume(stage, readers, (program, source), body, (index, pc + 1), slot)?;
                Effect::Virtual
            };
            body.before[pc + 1].as_mut()?.effect = Some(effect);
            readers.retire_read(parent, atom, (index, pc + 1));
        }
        body.before[pc].as_mut()?.effect = Some(Effect::Virtual);
        body.before[pc + 1].as_mut()?.slots[reg.index()] = Slot::UNSET;
        Some(())
    }

    fn unused(
        &self, stage: &Abstract, program: &ResidualProgram, source: &Body<'_>,
        body: &Solved, pc: usize, pair: &[WideInstruction],
    ) -> Option<Register> {
        if pair[1].op() != Op::GetField || body.leaders.contains(pc + 1) {
            return None;
        }
        let result = pair[0].defined_register()?;
        let read = body.before[pc + 1].as_ref()?;
        let eligible = match self {
            Self::Builder => false,
            Self::Literal(site) => plain_call(pair[0]) && matches!(read.effect, Some(Effect::Constant(_) | Effect::Virtual))
                && views::single(stage, read.slots[result.index()]) == Some(*site),
            Self::Constructed(_) => pair[0].op() == Op::Construct
                && matches!(pair[1].field_lookup()?, FieldLookup::Atom { base, .. }
                    if base.register_index() == Some(result)),
        };
        (eligible && source.dead_at(program, body.source, pc + CALL_AND_READ, result)).then_some(result)
    }
}

impl PrivateResult {
    /// Walk backwards over producers, so a retired store can release both
    /// its value and receiver. No live use may observe either identity.
    fn discard_store_input(
        &self, stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &mut Solved, pc: usize,
    ) -> Option<()> {
        let call = source.code[pc];
        if call.returns_from_frame() { return None }
        match self {
            Self::Constructed(receiver) if call.op() == Op::Construct && receiver.owns(stage, body.source, pc) => {}
            Self::Builder | Self::Literal(_) if plain_call(call) => {}
            _ => return None,
        }
        let reg = call.defined_register()?;
        let end = super::reaching::last_virtual_use(program, source, body, pc, reg)?;
        body.before[pc].as_mut()?.effect = Some(Effect::Virtual);
        for row in body.before[pc + 1..=end].iter_mut().flatten() {
            row.slots[reg.index()] = Slot::UNSET;
        }
        Some(())
    }
}
