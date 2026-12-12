//! Lua's `setmetatable` of a table at its birth. A metatable whose one field is `__index`, a table, makes that table
//! the prototype of its target, as the runtime unifies them (`Vm::set_meta_descriptor`): the target's class takes it
//! as the next link of its prototype chain (`heap::Facts::protos`), the representation a JS class's replaced
//! prototype already has. A read that misses an object's own fields then follows the chain (`Facts::inherited`), so
//! `obj:m()` calls the closure its class holds, Static, with no walk at run time. Any other metatable declines and
//! names its field.
use super::heap::written_object;
use super::kinds::{Context, Out, Val};
use super::split_fold::dead_after;
use super::trails::{copy, named_writes};
use quench_runtime::bytecode::unfold::read_registers;
use quench_runtime::bytecode::{Register, Traits, WideInstruction, for_each_instruction_successor};
use quench_runtime::staged::meaning_residual::{
    is_make_closure_opcode, is_set_field_opcode, is_set_index_opcode,
};
use quench_runtime::{HostFunctionId, HostIntrinsic, MetaHook};

/// Whether Lua host function `function` is `setmetatable` (the runtime's `HostIntrinsic::SetMetaDescriptor`).
pub(super) fn sets_metatable(function: u32) -> bool {
    quench_lua::stdlib::function_intrinsic(HostFunctionId(function))
        == Some(HostIntrinsic::SetMetaDescriptor)
}

/// What the call at `pc` of `setmetatable` answers: its table, whose class takes the metatable's `__index` table as
/// its prototype from its birth (`born_class`).
pub(super) fn call(
    cx: &Context<'_>,
    (pc, instruction): (usize, WideInstruction),
    out: &mut Out,
    arguments: &[Val],
) -> Result<Val, String> {
    let [table, metatable] = arguments else {
        return Err(format!("setmetatable of {} arguments", arguments.len()));
    };
    if *table == Val::Unset {
        return Ok(Val::Unset);
    }
    let class = born_class(cx, pc, instruction, table)?;
    let Some(prototype) = index_table(cx, metatable)? else {
        return Ok(Val::Unset);
    };
    let cycles = out
        .facts
        .find_link(prototype, |link, _| (link == class).then_some(()))
        .is_some();
    if prototype == class || cycles {
        return Err("a metatable whose __index chain reaches its own table".into());
    }
    out.facts.store_prototype(class, &Val::Object(prototype))?;
    if let Val::Object(metatable) = metatable {
        if sole_reader(cx, pc, instruction.call_window().base + 1, *metatable) {
            out.facts.unread_metatables.insert(*metatable as usize);
        }
    }
    Ok(*table)
}

/// Whether the metatable the call at `pc` passes in register `argument` is a literal of `class` whose object only the
/// call reads: the code from the literal to the call neither reads nor stores into it, and no path past the call reads
/// the register (`dead_after`). The call's answer then never needs the object, so the literal builds none.
fn sole_reader(cx: &Context<'_>, pc: usize, argument: Register, class: u32) -> bool {
    let Some((at, read)) = birth(cx, pc, argument) else {
        return false;
    };
    !read
        && cx.bodies.literal_class(cx.function, at) == Some(class)
        && dead_after(cx.program, cx.bodies.code(cx.function), pc, argument)
}

/// The class of the table the call passes first, where the code built it at a literal site straight before the call
/// (`birth`): every object of that class then holds the metatable from its birth, as a JS object holds its
/// constructor's prototype, so no read of one sees it without.
fn born_class(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    table: &Val,
) -> Result<u32, String> {
    let Val::Object(class) = table else {
        return Err(format!("setmetatable of {table:?}"));
    };
    birth(cx, pc, instruction.call_window().base)
        .filter(|(at, _)| cx.bodies.literal_class(cx.function, *at) == Some(*class))
        .map(|_| *class)
        .ok_or_else(|| "setmetatable of a table some code may read before it".into())
}

/// The table `__index` names in a metatable of kind `metatable`, where `__index` is the metatable's one metamethod
/// (`METAMETHOD_NAMES`); its other fields are the class's own, which a table that is its own prototype reads as
/// ordinary fields. `None` where no round has joined it yet.
fn index_table(cx: &Context<'_>, metatable: &Val) -> Result<Option<u32>, String> {
    let class = match metatable {
        Val::Unset => return Ok(None),
        Val::Object(class) => *class,
        other => return Err(format!("setmetatable to {other:?}")),
    };
    let index = quench_lua::stdlib::METAMETHOD_NAMES[MetaHook::Index as usize];
    let fields = cx.facts.classes.get(class as usize).map_or(&[][..], Vec::as_slice);
    let name = |atom: u32| cx.program.atoms.get(atom as usize);
    let hooks: Vec<(u32, Val)> = fields
        .iter()
        .filter(|(atom, _)| {
            name(*atom).is_some_and(|field| quench_lua::stdlib::METAMETHOD_NAMES.contains(&field))
        })
        .copied()
        .collect();
    match hooks.as_slice() {
        [] if !cx.facts.settled() => Ok(None),
        [(atom, Val::Object(table))] if name(*atom) == Some(index) => Ok(Some(*table)),
        [(atom, Val::Unset)] if name(*atom) == Some(index) => Ok(None),
        [(atom, kind)] if name(*atom) == Some(index) => {
            Err(format!("a metatable whose __index is {kind:?}"))
        }
        hooks => Err(format!(
            "a metatable of the hooks {:?}",
            hooks.iter().map(|(atom, _)| name(*atom)).collect::<Vec<_>>()
        )),
    }
}

/// The pc of the literal whose table the call at `pc` passes as `argument`, where the code from it to the call runs
/// straight (no edge lands or leaves) and does nothing with the table but store into it and copy it (`untouched`).
/// Frame places are the registers, then the locals (`trails::copy`), as a captured table lives in a local.
fn birth(cx: &Context<'_>, pc: usize, argument: Register) -> Option<(usize, bool)> {
    let code = cx.bodies.code(cx.function);
    let mut held = usize::from(argument);
    for at in (0..pc).rev() {
        let instruction = code[at];
        if cx.bodies.lands(cx.function, at + 1) || leaves(at, instruction) {
            return None;
        }
        if !named_writes(cx.registers, instruction).contains(&held) {
            continue;
        }
        if super::bodies::is_literal(instruction) {
            let table = usize::from(instruction.defined_register()?);
            return untouched(cx, &code[at + 1..pc], table, usize::from(argument))
                .map(|read| (at, read));
        }
        let (target, source) = copy(cx.registers, instruction)?;
        if usize::from(target) != held {
            return None;
        }
        held = usize::from(source);
    }
    None
}

/// Whether control from `at` goes anywhere but the next instruction.
fn leaves(at: usize, instruction: WideInstruction) -> bool {
    let mut elsewhere = false;
    for_each_instruction_successor(at, instruction, |to| elsewhere |= to != at + 1);
    elsewhere
}

/// Whether `between` reads the table in frame place `table` only to store into it or copy it, and leaves a copy in
/// `argument`; `Some` with whether the code reads it at all (a store into it or a copy of it does). While a local holds
/// it, no local is read but by a copy and no closure is made, so no other code can.
fn untouched(
    cx: &Context<'_>,
    between: &[WideInstruction],
    table: usize,
    argument: usize,
) -> Option<bool> {
    let mut holders = vec![table];
    let mut touched = false;
    for instruction in between {
        let Ok(read) = read_registers(*instruction) else {
            return None;
        };
        let plain = copy(cx.registers, *instruction);
        let copied = plain
            .filter(|(_, source)| holders.contains(&usize::from(*source)))
            .map(|(target, _)| usize::from(target));
        let reads = read.iter().any(|register| holders.contains(&usize::from(*register)));
        let in_local = holders.iter().any(|held| *held >= cx.registers);
        let escapes = (reads && !stores_into(*instruction, &read, &holders))
            || (in_local && plain.is_none() && reaches_locals(*instruction));
        if copied.is_none() && escapes {
            return None;
        }
        touched |= reads;
        let written = named_writes(cx.registers, *instruction);
        holders.retain(|held| !written.contains(held));
        holders.extend(copied);
    }
    holders.contains(&argument).then_some(touched)
}

/// Whether `instruction` reads a local other than by a copy, or makes a closure, which may read any local it captures.
fn reaches_locals(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::FRAME_LOCAL_LOAD) || is_make_closure_opcode(instruction)
}

/// Whether `instruction` stores into a table `holders` hold a value and key no holder holds (a constructor's field).
fn stores_into(instruction: WideInstruction, read: &[Register], holders: &[usize]) -> bool {
    let Some(object) = written_object(instruction) else {
        return false;
    };
    (is_set_field_opcode(instruction) || is_set_index_opcode(instruction))
        && holders.contains(&usize::from(object))
        && read
            .iter()
            .filter(|register| **register != object)
            .all(|register| !holders.contains(&usize::from(*register)))
}
