//! The environments a closure's captures read and write (`capture`, `store_capture`): which
//! functions' environments a capture walks, the value each slot holds, and the environments
//! that are shared records (`Facts::boxed`).
use super::*;

impl Facts {
    /// Makes each environment of `scopes` a shared record.
    pub(in crate::aot::residual) fn box_scopes(&mut self, scopes: &[u32]) {
        for scope in scopes {
            if let Some(boxed) = self.boxed.get_mut(*scope as usize) {
                *boxed = true;
            }
        }
    }

    /// Whether `function`'s environment is a record its closures share, noted as a read of the solve under way.
    pub(in crate::aot::residual) fn is_boxed(&self, function: u32) -> bool {
        super::reuse::note(|reads| reads.boxed(function));
        self.boxed.get(function as usize) == Some(&true)
    }

    /// The function that made `function`'s closures, where known, noted as a read of the solve under way.
    pub(in crate::aot::residual) fn parent(&self, function: u32) -> Option<u32> {
        super::reuse::note(|reads| reads.parent(function));
        self.parents.get(function as usize).copied().flatten()
    }

    /// Whether `function` allocates its environment record at its entry (boxed, and not the entry's static one).
    pub(in crate::aot::residual) fn records(&self, function: u32) -> bool {
        function != self.entry && self.is_boxed(function)
    }

    /// Whether a closure of `function` holds its maker's environment record (`Val::Bound`): its maker records one.
    pub(in crate::aot::residual) fn bound(&self, function: u32) -> bool {
        self.parent(function)
            .is_some_and(|maker| self.records(maker))
    }

}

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
pub(in crate::aot::residual) fn capture_home(cx: &Context<'_>, instruction: WideInstruction) -> Option<usize> {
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
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<Val, String> {
    let scopes = scopes(cx.facts, cx.function, instruction.capture_depth());
    let Some(frame) = scopes.last() else {
        return Ok(Val::Unset);
    };
    let value = captured(cx.facts, *frame, instruction);
    if matches!(value, Val::Method(_) | Val::Top) {
        return Err(format!("a capture of {value:?}"));
    }
    if read_boxes(&value) {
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

/// What the environment `frame` holds in the slot the capture of `instruction` names, joined over every store to it.
pub(in crate::aot::residual) fn captured(facts: &Facts, frame: u32, instruction: WideInstruction) -> Val {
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
        super::kinds::unbind(state, home);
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
        super::kinds::unbind(state, home);
        state[home] = Val::Top;
    }
}
