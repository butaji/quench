//! The rounds of the solve: each round solves the reached functions, enters the calls they made, and settles.
use super::*;

/// The most passes over the program's functions before the analysis gives up.
const MOST_ROUNDS: usize = 64;
/// The first rounds a parameter's kind joins its callers' arguments exactly (`IntRange::join`), so an argument the
/// caller's solution has narrowed keeps that range; past them the join widens (`Val::join`), which ends the rounds.
const EXACT_ARGUMENT_ROUNDS: usize = 4;

/// Unsets the parameters and `this` of each function but the entry that no call of the round targets: a call that a
/// split moved to a copy no longer joins into it, so its join holds no stale kind. A function with calls keeps its
/// joins (`enter`), which only grow.
fn reset_uncalled(functions: &mut [Option<FunctionKinds>], entry: u32, called: &[u32]) -> bool {
    let mut changed = false;
    for (index, slot) in functions.iter_mut().enumerate() {
        let uncalled = index != entry as usize && !called.contains(&(index as u32));
        if let (true, Some(known)) = (uncalled, slot.as_mut()) {
            let unset =
                known.this == Val::Unset && known.params.iter().all(|param| *param == Val::Unset);
            changed |= !unset;
            known.params = vec![Val::Unset; known.params.len()];
            known.this = Val::Unset;
        }
    }
    changed
}

/// The kinds of `program` with its functions' instructions `bodies`.
pub(in crate::aot::residual) fn analyze_bodies(
    program: &ResidualProgram,
    bodies: super::super::bodies::Bodies,
    splits: &mut Vec<super::super::bodies::Specialized>,
) -> Result<Analysis, String> {
    let (entry, mut functions, mut facts) = start(program, &bodies)?;
    let mut reach = Reach::default();
    let mut reuse = super::super::reuse::Reuse::default();
    let mut declines = super::super::declines::Declines::new(bodies.count());
    for round in 0..MOST_ROUNDS {
        reach.observe(round, functions.iter().flatten().count());
        reuse.observe(&facts, LATE_WIDENING.with(std::cell::Cell::get));
        let (next, changed) = settle_round(
            (program, &bodies, entry),
            &mut functions,
            facts,
            splits,
            round,
            (&mut reuse, &mut declines),
        )?;
        facts = next;
        // The first fixpoint has joined every store: the rounds go on with absent fields read as `undefined`.
        if !changed && !facts.settled {
            facts.settled = true;
            continue;
        }
        if !changed {
            refused(&functions, &declines)?;
            return settled(program, entry, bodies, functions, facts);
        }
    }
    // The refusals of the last round, where it holds any, name what kept the kinds from settling as well.
    refused(&functions, &declines)?;
    Err("the kinds did not settle".into())
}

/// The module body's entry, the functions with it entered, and the heap's facts before the first round.
fn start(
    program: &ResidualProgram,
    bodies: &super::super::bodies::Bodies,
) -> Result<(u32, Vec<Option<FunctionKinds>>, super::super::heap::Facts), String> {
    let entry = module_body(program)?;
    let mut functions: Vec<Option<FunctionKinds>> = vec![None; bodies.count()];
    let params = vec![Val::Undefined; usize::from(program.function(entry as usize).params)];
    *functions.get_mut(entry as usize).ok_or("no module body")? =
        Some(FunctionKinds::called(params, Val::Undefined));
    let keys = super::super::heap::InternedKeys::of(&program.atoms);
    let mut facts = super::super::heap::Facts::new(bodies.count(), bodies.classes(), entry, keys);
    super::super::heap::share_prototypes(&mut facts, bodies.copy_origins());
    super::super::stdin_lines::link(program, entry, &mut facts);
    Ok((entry, functions, facts))
}

/// One round: each reached function solved over the round's `facts` (`solve_round`), then the calls the round made entered
/// (`enter_calls`) and the arrays linked (`super::super::union::link_arrays`). Returns the facts after the round and whether any kind
/// changed.
fn settle_round(
    (program, bodies, entry): (&ResidualProgram, &super::super::bodies::Bodies, u32),
    functions: &mut [Option<FunctionKinds>],
    facts: super::super::heap::Facts,
    splits: &mut Vec<super::super::bodies::Specialized>,
    round: usize,
    (reuse, declines): (
        &mut super::super::reuse::Reuse,
        &mut super::super::declines::Declines,
    ),
) -> Result<(super::super::heap::Facts, bool), String> {
    let exact = round < EXACT_ARGUMENT_ROUNDS;
    let mut out = round_out(bodies, &facts);
    let solved = solve_round(
        (program, bodies),
        functions,
        &facts,
        &mut out,
        (reuse, declines),
        (splits, exact),
    )?;
    let calls = std::mem::take(&mut out.calls);
    let entered = enter_calls(
        (program, bodies, entry, &out.facts),
        functions,
        calls,
        (splits, exact),
        reuse,
    )?;
    let mut changed = solved || entered;
    super::super::union::link_arrays(functions, &mut out.facts);
    changed |= out.facts != facts;
    Ok((out.facts, changed))
}

/// The output a round's solves write, starting from the facts they solve over, where each copy takes the maker of the
/// function it copies.
fn round_out(bodies: &super::super::bodies::Bodies, facts: &super::super::heap::Facts) -> Out {
    let mut out = Out {
        calls: Vec::new(),
        facts: facts.clone(),
    };
    // A copy makes no closure, so it takes the maker of the function it copies (`Facts::bound`, `scopes`).
    for (copy, origin) in bodies.copy_origins() {
        out.facts.parents[copy] = facts.parents[origin];
    }
    out
}

/// Enters each of a round's `calls` (`enter`, with exact arguments where `exact`) and resets the functions none of
/// them called (`reset_uncalled`), telling `reuse` of each signature that changed: whether a function's kinds changed.
fn enter_calls(
    (program, bodies, entry, facts): (
        &ResidualProgram,
        &super::super::bodies::Bodies,
        u32,
        &super::super::heap::Facts,
    ),
    functions: &mut [Option<FunctionKinds>],
    calls: Vec<Call>,
    (splits, exact): (&mut Vec<super::super::bodies::Specialized>, bool),
    reuse: &mut super::super::reuse::Reuse,
) -> Result<bool, String> {
    let before = super::super::reuse::signatures(functions);
    let called: Vec<u32> = calls.iter().map(|call| call.0).collect();
    let mut changed = false;
    for call in calls.iter().cloned() {
        changed |= enter(functions, call, (program, bodies, facts), splits, exact)?;
    }
    group_sites(functions, &calls, (program, bodies, facts), splits);
    changed |= reset_uncalled(functions, entry, &called);
    let after = super::super::reuse::signatures(functions);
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

/// Solves the reached functions over the round's `facts`, pass after pass, the callees a pass reaches for the first
/// time in the next (`reach_callees`): whether a function's kinds changed or a function was reached.
fn solve_round(
    (program, bodies): (&ResidualProgram, &super::super::bodies::Bodies),
    functions: &mut [Option<FunctionKinds>],
    facts: &super::super::heap::Facts,
    out: &mut Out,
    solves: (
        &mut super::super::reuse::Reuse,
        &mut super::super::declines::Declines,
    ),
    (splits, exact): (&mut Vec<super::super::bodies::Specialized>, bool),
) -> Result<bool, String> {
    let (reuse, declines) = solves;
    let mut pass: Vec<usize> = (0..functions.len())
        .filter(|at| functions[*at].is_some())
        .collect();
    let mut changed = false;
    while !pass.is_empty() {
        let first_call = out.calls.len();
        changed |= solve_pass(
            (program, bodies),
            &pass,
            functions,
            facts,
            out,
            (reuse, declines),
        );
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

/// Solves each function of `pass` once, in order, over the round's `facts`: a function none of whose inputs changed
/// since its last solve takes that solve's kinds and calls (`super::super::reuse::Reuse`). A function that declines is noted in
/// `declines` and keeps its kinds, so the others solve on and one pass names every decline. Whether a function's
/// kinds changed.
fn solve_pass(
    (program, bodies): (&ResidualProgram, &super::super::bodies::Bodies),
    pass: &[usize],
    functions: &mut [Option<FunctionKinds>],
    facts: &super::super::heap::Facts,
    out: &mut Out,
    (reuse, declines): (
        &mut super::super::reuse::Reuse,
        &mut super::super::declines::Declines,
    ),
) -> bool {
    let mut changed = false;
    for &index in pass {
        let Some(current) = undeclined(functions, declines, index) else {
            continue;
        };
        if let Some(calls) = reuse.hit(index, current) {
            out.calls.extend_from_slice(calls);
            continue;
        }
        let first = out.calls.len();
        match solve((program, bodies), index, current, functions, facts, out) {
            Ok(solved) => {
                let solved = widened_answer(current, solved);
                let calls = out.calls[first..].to_vec();
                keep_solve(reuse, (index, facts, bodies), current, &solved, calls);
                changed |= solved != *current;
                functions[index] = Some(solved);
            }
            // The calls it made before the decline stay: their callees are solved too, so a decline
            // in a caller hides none in its callees.
            Err(reason) => declines.note(index, reason),
        }
    }
    changed
}

/// The kinds function `index` holds for a pass to solve: none where it has no kinds or declined.
fn undeclined<'a>(
    functions: &'a [Option<FunctionKinds>],
    declines: &super::super::declines::Declines,
    index: usize,
) -> Option<&'a FunctionKinds> {
    functions[index]
        .as_ref()
        .filter(|_| !declines.declined(index))
}

/// A late round widens what a function answers against its last answer, as it widens its joins: a recursion whose
/// result grows a step a round (`1 + f(tail)`) would otherwise never settle.
fn widened_answer(current: &FunctionKinds, mut solved: FunctionKinds) -> FunctionKinds {
    if LATE_WIDENING.with(std::cell::Cell::get) {
        solved.returns = current.returns.join(&solved.returns);
        solved.throws = current.throws.join(&solved.throws);
    }
    solved
}

/// Tells `reuse` of a solve and its `calls`. The solve read the signatures as they stood before its own: a change
/// of its own is one it did not read.
fn keep_solve(
    reuse: &mut super::super::reuse::Reuse,
    (index, facts, bodies): (
        usize,
        &super::super::heap::Facts,
        &super::super::bodies::Bodies,
    ),
    current: &FunctionKinds,
    solved: &FunctionKinds,
    calls: Vec<Call>,
) {
    let signed = (&solved.returns, &solved.throws) != (&current.returns, &current.throws);
    reuse.keep(index, (facts, bodies.captures(index as u32)), solved, calls);
    if signed {
        reuse.signature_changed(index);
    }
}

/// The functions a pass's `calls` reach that no call reached before, entered with every one of those calls: they are
/// solved in the same round, over their whole input, rather than in the next. Discovery then takes one round per pass,
/// not per call depth, and the late widening (`Reach`) starts once the reachable functions are known. An entry into an
/// unreached function records the clashes between its callers as the round's end would (`enter`), which enters every
/// call again (`enter_calls`), a join that keeps them.
fn reach_callees(
    functions: &mut [Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (
        &ResidualProgram,
        &super::super::bodies::Bodies,
        &super::super::heap::Facts,
    ),
    (splits, exact): (&mut Vec<super::super::bodies::Specialized>, bool),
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

/// The parameters of `function` no register homes (`unfold::parameter_homes`): each is the local slot of its index.
pub(in crate::aot::residual) fn unhomed(function: &quench_runtime::bytecode::Function) -> Vec<u16> {
    let homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    (0..function.params)
        .filter(|argument| !homes.iter().any(|(homed, _)| homed == argument))
        .collect()
}
