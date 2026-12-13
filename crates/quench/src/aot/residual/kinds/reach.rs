//! The reach rounds of a solve: which functions it has reached, and the callees each round enters.
use super::*;

/// The functions a solve has reached and the round that last reached a new one, which the widening stage counts
/// from (`Widening`).
#[derive(Default)]
pub(super) struct Reach {
    functions: usize,
    since: usize,
}

/// Enters each of a round's `calls` (`enter`, with exact arguments where `exact`) and resets the functions none of
/// them called (`reset_uncalled`), telling `reuse` of each signature that changed: whether a function's kinds changed.
pub(super) fn enter_calls(
    (program, bodies, entry, facts): (
        &ResidualProgram,
        &crate::aot::residual::bodies::Bodies,
        u32,
        &crate::aot::residual::heap::Facts,
    ),
    functions: &mut [Option<FunctionKinds>],
    calls: Vec<Call>,
    (splits, exact): (&mut Vec<crate::aot::residual::bodies::Specialized>, bool),
    reuse: &mut crate::aot::residual::reuse::Reuse,
) -> Result<bool, String> {
    let before = crate::aot::residual::reuse::signatures(functions);
    let called: Vec<u32> = calls.iter().map(|call| call.0).collect();
    let mut changed = false;
    for call in calls.iter().cloned() {
        changed |= enter(functions, call, (program, bodies, facts), splits, exact)?;
    }
    group_sites(functions, &calls, (program, bodies, facts), splits);
    changed |= reset_uncalled(functions, entry, &called);
    let after = crate::aot::residual::reuse::signatures(functions);
    for (at, _) in before
        .iter()
        .zip(&after)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
    {
        reuse.signature_changed(at);
    }
    Ok(changed)
}

/// Solves each reached function once, in order, over the round's `facts`: a function none of whose inputs changed
/// since its last solve takes that solve's kinds and calls (`reuse::Reuse`). Whether any solve changed its function.
pub(super) fn solve_round(
    (program, bodies): (&ResidualProgram, &crate::aot::residual::bodies::Bodies),
    functions: &mut [Option<FunctionKinds>],
    facts: &crate::aot::residual::heap::Facts,
    out: &mut Out,
    reuse: &mut crate::aot::residual::reuse::Reuse,
    (splits, exact): (&mut Vec<crate::aot::residual::bodies::Specialized>, bool),
) -> Result<bool, String> {
    let mut pass: Vec<usize> = (0..functions.len())
        .filter(|at| functions[*at].is_some())
        .collect();
    let mut changed = false;
    while !pass.is_empty() {
        let first_call = out.calls.len();
        changed |= solve_pass((program, bodies), &pass, functions, facts, out, reuse)?;
        pass = reach_callees(
            functions,
            &out.calls[first_call..],
            (program, bodies, facts),
            (splits, exact),
        )?;
        changed |= !pass.is_empty();
    }
    Ok(changed)
}

/// A late round widens what a function answers against its last answer, as it widens its joins: a recursion whose
/// result grows a step a round (`1 + f(tail)`) would otherwise never settle.
fn widen_signature(solved: &mut FunctionKinds, current: &FunctionKinds, lattice: &Lattice) {
    if lattice.stage() != Widening::Every {
        solved.returns = current.returns.join(&solved.returns, lattice);
        solved.throws = current.throws.join(&solved.throws, lattice);
    }
}

/// Solves each function of `pass` once, in order (`solve_round`): whether a function's kinds changed.
pub(super) fn solve_pass(
    (program, bodies): (&ResidualProgram, &crate::aot::residual::bodies::Bodies),
    pass: &[usize],
    functions: &mut [Option<FunctionKinds>],
    facts: &crate::aot::residual::heap::Facts,
    out: &mut Out,
    reuse: &mut crate::aot::residual::reuse::Reuse,
) -> Result<bool, String> {
    let mut changed = false;
    for &index in pass {
        let Some(current) = functions[index].as_ref() else {
            continue;
        };
        if let Some(calls) = reuse.hit(index, current) {
            out.calls.extend_from_slice(calls);
            continue;
        }
        let first = out.calls.len();
        crate::aot::residual::reuse::take_reads();
        let mut solved = solve((program, bodies), index, current, functions, facts, out)?;
        let reads = crate::aot::residual::reuse::take_reads();
        widen_signature(&mut solved, current, &facts.run.lattice);
        // The solve read the signatures as they stood before its own: a change of its own is one it did not read.
        let signed = (&solved.returns, &solved.throws) != (&current.returns, &current.throws);
        reuse.keep(
            index,
            (facts, bodies.captures(index as u32)),
            &solved,
            (out.calls[first..].to_vec(), reads),
        );
        if signed {
            reuse.signature_changed(index);
        }
        changed |= solved != *current;
        functions[index] = Some(solved);
    }
    Ok(changed)
}

/// The functions a pass's `calls` reach that no call reached before, entered with every one of those calls: they are
/// solved in the same round, over their whole input, rather than in the next. Discovery then takes one round per pass,
/// not per call depth, and the late widening (`Reach`) starts once the reachable functions are known. An entry into an
/// unreached function records the clashes between its callers as the round's end would (`enter`), which enters every
/// call again (`enter_calls`), a join that keeps them.
pub(super) fn reach_callees(
    functions: &mut [Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (
        &ResidualProgram,
        &crate::aot::residual::bodies::Bodies,
        &crate::aot::residual::heap::Facts,
    ),
    (splits, exact): (&mut Vec<crate::aot::residual::bodies::Specialized>, bool),
) -> Result<Vec<usize>, String> {
    let fresh: Vec<usize> = calls
        .iter()
        .map(|call| call.0 as usize)
        .filter(|callee| functions.get(*callee).is_some_and(Option::is_none))
        .collect();
    for call in calls
        .iter()
        .filter(|call| fresh.contains(&(call.0 as usize)))
    {
        enter(
            functions,
            call.clone(),
            (program, bodies, facts),
            splits,
            exact,
        )?;
    }
    let mut reached = fresh;
    reached.sort_unstable();
    reached.dedup();
    Ok(reached)
}

impl Reach {
    /// Notes that round `round` starts with `functions` reached, and sets its widening stage.
    pub(super) fn observe(&mut self, round: usize, functions: usize, lattice: &Lattice) {
        use quench_runtime::vm::tier_policy::{RESIDUAL_THRESHOLD_ROUNDS, RESIDUAL_WIDTH_ROUNDS};
        if functions != self.functions {
            (self.functions, self.since) = (functions, round);
        }
        let stage = match round - self.since {
            past if past < RESIDUAL_THRESHOLD_ROUNDS => Widening::Every,
            past if past < RESIDUAL_WIDTH_ROUNDS => Widening::Compared,
            _ => Widening::Width,
        };
        lattice.set_stage(stage);
    }
}

/// The parameters of `function` no register homes (`unfold::parameter_homes`): each is the local slot of its index.
pub(in crate::aot::residual) fn unhomed(function: &quench_runtime::bytecode::Function) -> Vec<u16> {
    let homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    (0..function.params)
        .filter(|argument| !homes.iter().any(|(homed, _)| homed == argument))
        .collect()
}

/// Whether an argument that `before` held and `after` passes could take a copy of the callee: it joins the parameter to
/// no kind, where both are kinds, or it is a closure other than the one the callee's other calls pass (a Static input:
/// Futamura's residual is one per closure, so a class a maker builds from it is that closure's own), or an object of a
/// class that replaces a prototype where the parameter joins other values (a copy per class keeps each replacement one
/// class's). `this` is an input as the arguments are.
pub(super) fn differs(
    facts: &crate::aot::residual::heap::Facts,
    joined: &Val,
    before: Option<&Val>,
    after: Option<&Val>,
) -> bool {
    match (before, after) {
        (Some(Val::Closure(a)), Some(Val::Closure(b))) => a != b,
        (Some(_), Some(Val::Object(class))) if facts.prototype_objects.contains(class) => {
            *joined != Val::Object(*class)
        }
        (None | Some(Val::Unset | Val::Top), _) | (_, None | Some(Val::Unset | Val::Top)) => false,
        // A join the old analysis left at `Top` (an array union is that join, of several sites) splits the callee.
        _ => matches!(joined, Val::Top | Val::Arrays(_)),
    }
}
