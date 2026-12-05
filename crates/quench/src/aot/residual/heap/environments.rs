//! The environments an activation's captures read and write: the functions whose frames a capture walks out through,
//! the value a capture holds, and the home where an activation keeps what it last read or wrote of a capture.
use super::super::kinds::{self, Context, Val, register};
use super::facts::Facts;
use quench_runtime::bytecode::{Traits, WideInstruction};

/// The functions whose environments a capture `depth` scopes out of `function` walks: its maker, then each maker
/// out, the last the one whose environment holds the slot; empty where a maker is not known yet.
pub(in crate::aot::residual) fn scopes(facts: &Facts, function: u32, depth: u16) -> Vec<u32> {
    let mut scopes = Vec::new();
    let mut frame = facts.parents.get(function as usize).copied().flatten();
    for _ in 0..=depth {
        let Some(at) = frame else {
            return Vec::new();
        };
        scopes.push(at);
        frame = facts.parents.get(at as usize).copied().flatten();
    }
    scopes
}

/// The captures `code` reads or writes, as (depth, slot), each once, in order.
pub(in crate::aot::residual) fn captures(code: &[WideInstruction]) -> Vec<(u16, u16)> {
    let mut captures: Vec<(u16, u16)> = code
        .iter()
        .filter(|instruction| {
            let traits = instruction.op().traits();
            traits.has(Traits::CAPTURE_LOAD) || traits.has(Traits::CAPTURE_STORE)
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

/// The first home past the captures' (`capture_home`).
pub(super) fn field_homes(cx: &Context<'_>) -> usize {
    cx.registers
        + usize::from(cx.program.function(cx.bodies.origin(cx.function)).locals)
        + cx.bodies.captures(cx.function).len()
}

/// The value a capture reads: what the environment of the function `depth` frames out holds in `slot`, joined
/// over every store to it. A value the build holds whole (a closure, a text) is the same in every activation; any
/// other makes each environment on the way a record its closures share (`Facts::boxed`).
pub(in crate::aot::residual) fn capture(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<Val, String> {
    let scopes = scopes(cx.facts, cx.function, instruction.capture_depth());
    let Some(frame) = scopes.last() else {
        return Ok(Val::Unset);
    };
    let value = cx
        .facts
        .env
        .get(*frame as usize)
        .and_then(|locals| locals.get(usize::from(instruction.capture_slot())))
        .cloned()
        .unwrap_or(Val::Unset);
    if matches!(value, Val::Method(_) | Val::Top) {
        return Err(format!("a capture of {value:?}"));
    }
    if !value.whole() && value != Val::Unset {
        facts.box_scopes(&scopes);
    }
    // What this activation last read or wrote there, where no call since may have changed it.
    let Some(home) = capture_home(cx, instruction) else {
        return Ok(value);
    };
    let value = match state.get(home) {
        Some(Val::Top | Val::Unset) | None => value,
        Some(known) => known.clone(),
    };
    if let Some(slot) = state.get_mut(home) {
        *slot = value.clone();
    }
    Ok(value)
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
        kinds::unbind(state, home);
        state[home] = value.clone();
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
pub(super) fn forget_captures(cx: &Context<'_>, state: &mut [Val]) {
    let start =
        cx.registers + usize::from(cx.program.function(cx.bodies.origin(cx.function)).locals);
    let end = field_homes(cx);
    for home in start..end.min(state.len()) {
        kinds::unbind(state, home);
        state[home] = Val::Top;
    }
}
