//! A protected evaluation can have a known primary result even when
//! its exception payload is dynamic. Elide it only when all its steps
//! are quiet and the consumer discards that payload.
use super::*;
use crate::bytecode::Op;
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
    (result == store.register_a()
        && source.dead_at(program, body.source, pc + WITH_STORE, result))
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
            store.slots[usize::from(temp)] = Slot::UNSET;
        }
    }
    solution.retain_called();
}
