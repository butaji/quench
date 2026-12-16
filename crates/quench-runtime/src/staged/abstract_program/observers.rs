//! A protected evaluation can have a known primary result even when
//! its exception payload is dynamic. Elide it only when all its steps
//! are quiet and the consumer discards that payload.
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
    for row in &body.before {
        match row.as_ref().and_then(|r| r.effect) {
            Some(Effect::Environment { write: false, .. } | Effect::Branch(false)) => {}
            Some(Effect::Field {
                access: Access::Read(..),
                base,
                ..
            }) if plain_read(stage, base) => {}
            Some(Effect::Concatenate([TextPart::Text(_), TextPart::Text(_)])) => {}
            Some(Effect::Abrupt) => return true,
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
        || !matches!(body.count, Count::Multiple(_))
    {
        return None;
    }
    let function = program.function(body.source as usize);
    let mut pc = 0;
    let mut caught = false;
    loop {
        let row = body.before.get(pc)?.as_ref()?;
        let ins = function.instruction_at(pc);
        match (ins.op(), row.effect) {
            (Op::LoadLocal | Op::LoadConst | Op::LoadName, None) => pc += 1,
            (Op::CallArray, Some(Effect::Direct(target))) if !caught => {
                let callee = solution.solved.get(target as usize)?.as_ref()?;
                if !raises(stage, program, callee) {
                    return None;
                }
                pc = function.handler_at(pc as u32)?.target as usize;
                caught = true;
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

#[cold]
fn discarded(
    program: &ResidualProgram,
    body: &Solved,
    source: &Body<'_>,
    pc: usize,
) -> Option<(u32, crate::bytecode::Register)> {
    let [call, take, store] = source.code.get(pc..pc + WITH_STORE)? else {
        return None;
    };
    let [Some(producer), Some(consumer), Some(write)] = body.before.get(pc..pc + WITH_STORE)?
    else {
        return None;
    };
    let Effect::Direct(target) = producer.effect? else {
        return None;
    };
    let Effect::TakeFirst(result) = consumer.effect? else {
        return None;
    };
    if !plain_call(*call)
        || !plain_call(*take)
        || store.op() != Op::StoreEnvLocal
        || !matches!(write.effect, Some(Effect::Virtual))
        || body.leaders.contains(pc + 1)
        || body.leaders.contains(pc + CALL_AND_TAKE)
    {
        return None;
    }
    (result == store.register_a() && source.dead_at(program, body.source, pc + WITH_STORE, result))
        .then_some((target, result))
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
            if !matches!(row.as_ref().and_then(|r| r.effect), Some(Effect::Direct(_))) {
                continue;
            }
            if let Some((target, temp)) = discarded(program, body, source, pc)
                && let Some(callee) = &solution.solved[target as usize]
                && let Some(value) = protected(stage, program, solution, callee)
            {
                proved.push((index, pc, value, temp));
            }
        }
    }
    if proved.is_empty() {
        return;
    }
    for (index, pc, value, temp) in proved {
        let Some(body) = &mut solution.solved[index] else {
            continue;
        };
        if let [Some(call), Some(take), Some(store)] = &mut body.before[pc..pc + WITH_STORE] {
            call.effect = Some(Effect::Constant(value));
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
        Self::literal(stage, program, context, body, quiet)
    }

    fn allocates(stage: &Abstract, body: &Solved, site: Site, pc: usize, ins: WideInstruction, row: &Snapshot) -> bool {
        use crate::staged::abstract_objects::Position;
        ins.op() == Op::MakeObjectLiteral && row.effect.is_none()
            && matches!(stage.sites[site as usize].0, Position::Allocation(owner, at)
                if owner == body.source && at as usize == pc)
    }

    fn literal(
        stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'_>, body: &Solved, quiet: &quiet::Quiet<'_>,
    ) -> Option<Self> {
        let site = views::single(stage, body.returned)?;
        stage.private_literal(site)?;
        let function = program.function(body.source as usize);
        let mut fresh = BitSet::new(usize::from(function.registers));
        for (pc, before) in body.before.iter().enumerate() {
            let Some(row) = before else { continue };
            let ins = function.instruction_at(pc);
            if quiet.admits(pc, ins, row) {
                if let Some(reg) = ins.defined_register() { fresh.remove(reg.index()); }
                continue;
            }
            if ins.op() == Op::Return || ins.returns_from_frame() {
                let result = quiet_return(stage, context, ins, row)?;
                return fresh.contains(result.index()).then_some(Self::Literal(site));
            }
            let dest = ins.defined_register()?.index();
            if Self::allocates(stage, body, site, pc, ins, row) || quiet_step(stage, ins, row.effect, site, &fresh)? {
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
    matches!(stage.host_value(row.slots[callee.index()]),
        Some(HostObject::Operation(_, HostRow::SetDescriptor { .. }))).then_some(source)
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
        let end = last_virtual_use(program, source, body, pc, reg)?;
        body.before[pc].as_mut()?.effect = Some(Effect::Virtual);
        for row in body.before[pc + 1..=end].iter_mut().flatten() {
            row.slots[reg.index()] = Slot::UNSET;
        }
        Some(())
    }
}

#[cold]
fn last_virtual_use(
    program: &ResidualProgram, source: &Body<'_>, body: &Solved, pc: usize, reg: Register,
) -> Option<usize> {
    let mut stored = false;
    for at in pc + 1..source.code.len() {
        let ins = source.code[at];
        if !super::prepared::linear(program, source, body, at) || ins.returns_from_frame() { return None }
        let row = body.before[at].as_ref()?;
        match (ins.op(), row.effect) {
            (Op::SetField | Op::SetFieldStrict, Some(Effect::Virtual)) =>
                stored |= [ins.register_a(), ins.register_b()].contains(&reg),
            (_, Some(Effect::Virtual)) | (Op::JumpBinaryFalse, Some(Effect::Branch(false))) => {}
            (Op::LoadConst, None) | (Op::LoadEnvLocal | Op::LoadCapture,
                Some(Effect::Environment { write: false, .. })) => {}
            _ => return None,
        }
        if ins.written_registers().any(|r| r == reg) { return None }
        if stored && source.dead_at(program, body.source, at + 1, reg) { return Some(at) }
    }
    None
}
