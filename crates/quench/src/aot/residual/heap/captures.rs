//! The captures of an activation: the environments a closure's captures read and write, and the homes where the
//! analysis keeps what an activation last read or wrote of them.
use super::super::kinds::{Context, Val, register};
use super::this_fields::field_homes;
use super::*;
use quench_runtime::bytecode::{Traits, WideInstruction};

/// The functions whose environments a capture `depth` scopes out of `function` walks: its maker, then each maker
/// out, the last the one whose environment holds the slot; empty where a maker is not known yet.
pub(in crate::aot::residual) fn scopes(facts: &Facts, function: u32, depth: u16) -> Vec<u32> {
    let mut scopes = Vec::new();
    let mut frame = facts.parent(function);
    for _ in 0..=depth {
        let Some(at) = frame else {
            return Vec::new();
        };
        scopes.push(at);
        frame = facts.parent(at);
    }
    scopes
}

/// The captures `code` reads or writes, as (depth, slot), each once, in order.
pub(in crate::aot::residual) fn captures(code: &[WideInstruction]) -> Vec<(u16, u16)> {
    capture_sites(code, |instruction| {
        instruction.op().traits().has(Traits::CAPTURE_LOAD)
    })
}

/// The captures `code` writes, as (depth, slot), each once, in order.
pub(in crate::aot::residual) fn capture_stores(code: &[WideInstruction]) -> Vec<(u16, u16)> {
    capture_sites(code, |_| false)
}

/// The captures of `code`'s capture stores and of the other instructions `also` keeps, as (depth, slot), each once,
/// in order.
fn capture_sites(
    code: &[WideInstruction],
    also: impl Fn(&WideInstruction) -> bool,
) -> Vec<(u16, u16)> {
    let mut captures: Vec<(u16, u16)> = code
        .iter()
        .filter(|instruction| {
            instruction.op().traits().has(Traits::CAPTURE_STORE) || also(instruction)
        })
        .map(|instruction| (instruction.capture_depth(), instruction.capture_slot()))
        .collect();
    captures.sort_unstable();
    captures.dedup();
    captures
}

/// The home past the frame's locals where the analysis keeps what the capture of `instruction` last read or wrote in
/// this activation (`Val::Top` where a call since may have written it): a read forwards it, so what a comparison
/// proved of the value read (an index below a length) holds at the next read of the same capture.
pub(in crate::aot::residual) fn capture_home(
    cx: &Context<'_>,
    instruction: WideInstruction,
) -> Option<usize> {
    let at = cx.bodies.captures(cx.function).iter().position(|capture| {
        *capture == (instruction.capture_depth(), instruction.capture_slot())
    })?;
    Some(cx.registers + usize::from(cx.program.function(cx.bodies.origin(cx.function)).locals) + at)
}

/// The value a capture reads: what the environment of the function `depth` frames out holds in `slot`, joined
/// over every store to it. A value the build holds whole (a closure, a text) is the same in every activation; any
/// other makes each environment on the way a record its closures share (`Facts::boxed`).
pub(in crate::aot::residual) fn capture(
    cx: &Context<'_>,
    pc: usize,
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<Val, String> {
    let scopes = scopes(cx.facts, cx.function, instruction.capture_depth());
    let Some(frame) = scopes.last() else {
        return Ok(Val::Unset);
    };
    let value = read_kind(cx, pc, instruction, *frame);
    if matches!(value, Val::Method(_) | Val::Top) {
        return Err(format!("a capture of {value:?}"));
    }
    if read_boxes(&value) {
        facts.box_scopes(&scopes);
    }
    // What this activation last read or wrote there, where no call since may have changed it and the slot holds it
    // in the same form: a store widens its word to the slot's (`slot_widen`), which the read then holds.
    let Some(home) = capture_home(cx, instruction) else {
        return Ok(value);
    };
    Ok(forward_capture(state, home, value))
}

/// What a capture read of `frame`'s slot holds at `pc`. A read before this activation stores the capture it stores
/// later (a lazy initialization, `x == null && (x = ...)`) of a `var` its own scope never assigns may see the slot
/// before any store: its `undefined`, which a pointer slot's zeroed word reads as (`environment_record`). A Number
/// slot's zeroed word is no `undefined`, and reads as the stores' kind.
fn read_kind(cx: &Context<'_>, pc: usize, instruction: WideInstruction, frame: u32) -> Val {
    let value = captured(cx.facts, frame, instruction);
    if !first_read_of_stored(cx, pc, instruction) || assigned_in_scope(cx, frame, instruction) {
        return value;
    }
    let absent = value.join(&Val::Undefined, &cx.facts.run.lattice);
    if absent.may_be_absent() {
        value
    } else {
        absent
    }
}

/// The kind a capture read holds from its home (`capture_home`): what this activation last read or wrote there, where
/// the slot holds it in the same form (`held_rank`). The read then records its kind in the home.
fn forward_capture(state: &mut [Val], home: usize, value: Val) -> Val {
    let value = match state.get(home) {
        Some(known)
            if !matches!(known, Val::Top | Val::Unset)
                && known.held_rank() == value.held_rank() =>
        {
            *known
        }
        _ => value,
    };
    if let Some(slot) = state.get_mut(home) {
        *slot = value;
    }
    value
}

/// Whether the capture read `instruction` at `pc` comes before every store of its capture in this function's code,
/// which stores it later: the first read of an activation, which no store of its own has filled yet.
fn first_read_of_stored(cx: &Context<'_>, pc: usize, instruction: WideInstruction) -> bool {
    let capture = (instruction.capture_depth(), instruction.capture_slot());
    let stores = |stored: &WideInstruction| {
        stored.op().traits().has(Traits::CAPTURE_STORE)
            && (stored.capture_depth(), stored.capture_slot()) == capture
    };
    let code = cx.bodies.code(cx.function);
    !code[..pc].iter().any(stores) && code[pc..].iter().any(stores)
}

/// Whether the function `frame` that declares the capture of `instruction` stores its slot itself.
fn assigned_in_scope(cx: &Context<'_>, frame: u32, instruction: WideInstruction) -> bool {
    let slot = instruction.capture_slot();
    cx.bodies.code(frame).iter().any(|stored| {
        let traits = stored.op().traits();
        traits.has(Traits::ENV_LOCAL_ACCESS)
            && traits.has(Traits::STORES_LOCAL_SLOT)
            && u32::from(quench_runtime::staged::window_slot(stored.imm())) == u32::from(slot)
    })
}

/// What the environment `frame` holds in the slot the capture of `instruction` names, joined over every store to it.
pub(in crate::aot::residual) fn captured(
    facts: &Facts,
    frame: u32,
    instruction: WideInstruction,
) -> Val {
    facts
        .env
        .get(frame as usize)
        .and_then(|locals| locals.get(usize::from(instruction.capture_slot())))
        .cloned()
        .unwrap_or(Val::Unset)
}

/// Whether a capture read of `value` makes each environment on its way a shared record: it is a value, and not one
/// the build holds whole.
pub(in crate::aot::residual) fn read_boxes(value: &Val) -> bool {
    !value.whole() && *value != Val::Unset
}

/// Joins a capture store's value into the slot of the environment `depth` frames out, which every environment
/// on the way keeps in a record its closures share (`Facts::boxed`).
pub(in crate::aot::residual) fn store_capture(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    if matches!(value, Val::Method(_)) {
        return Err("a capture store of a union's method".into());
    }
    if let Some(home) = capture_home(cx, instruction) {
        super::super::kinds::unbind(&cx.facts.run, state, home);
        state[home] = value;
    }
    let scopes = scopes(cx.facts, cx.function, instruction.capture_depth());
    let Some(frame) = scopes.last() else {
        return Ok(());
    };
    facts.store_env(*frame, usize::from(instruction.capture_slot()), &value);
    facts.box_scopes(&scopes);
    Ok(())
}

/// Forgets what this activation read of its captures (`capture_home`), as a call may write them.
pub(in crate::aot::residual) fn forget_captures(cx: &Context<'_>, state: &mut [Val]) {
    let start =
        cx.registers + usize::from(cx.program.function(cx.bodies.origin(cx.function)).locals);
    let end = field_homes(cx);
    for home in start..end.min(state.len()) {
        super::super::kinds::unbind(&cx.facts.run, state, home);
        state[home] = Val::Top;
    }
}
