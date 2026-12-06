//! The entry of a call into its callee's kinds (`enter`), the copies a clash asks for (`split_site`), and the grouping of
//! split sites into one copy per kinds group (`group_sites`).
use super::*;
use crate::aot::residual::{
    bodies::{Bodies, Specialized},
    heap::Facts,
    stdin_lines,
};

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

/// Whether an argument that `before` held and `after` passes could take a copy of the callee: it joins the parameter to
/// no kind, where both are kinds, or it is a closure other than the one the callee's other calls pass (a Static input:
/// Futamura's residual is one per closure, so a class a maker builds from it is that closure's own), or an object of a
/// class that replaces a prototype where the parameter joins other values (a copy per class keeps each replacement one
/// class's). `this` is an input as the arguments are.
fn differs(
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

/// Joins `call`'s arguments and `this` into its callee's kinds: whether they changed. A call whose kinds clash with the
/// callee's asks for a copy of the callee at its site (`split_site`).
pub(super) fn enter(
    functions: &mut [Option<FunctionKinds>],
    (callee, arguments, this, site): Call,
    (program, bodies, facts): (&ResidualProgram, &Bodies, &Facts),
    splits: &mut Vec<Specialized>,
    exact: bool,
) -> Result<bool, String> {
    stdin_lines::passed(arguments.iter().chain([&this]))?;
    let slot = functions
        .get_mut(callee as usize)
        .ok_or("a call to no function")?;
    let known = slot.get_or_insert_with(|| FunctionKinds::called(Vec::new(), Val::Unset));
    let params = joined_parameters(known, &arguments, exact);
    if clashes(facts, known, &params, &arguments, &this) {
        split_site(splits, (program, bodies, facts), callee, site);
    }
    let this = known.this.join(&this);
    let argc = known.argc.with(arguments.len());
    let plain = known.plain || !constructs(bodies, site);
    let changed =
        (&params, &this, argc, plain) != (&known.params, &known.this, known.argc, known.plain);
    (known.params, known.this, known.argc, known.plain) = (params, this, argc, plain);
    Ok(changed)
}

/// The parameters a call's arguments join into, each with its argument (`undefined` past the last): exactly by `hull` in
/// the first rounds, else by the widening `join`.
fn joined_parameters(known: &FunctionKinds, arguments: &[Val], exact: bool) -> Vec<Val> {
    (0..arguments.len().max(known.params.len()))
        .map(|at| {
            let (param, argument) = (
                known.params.get(at).unwrap_or(&Val::Unset),
                &arguments.get(at).map_or(Val::Undefined, Val::as_word),
            );
            if exact {
                param.hull(argument)
            } else {
                param.join(argument)
            }
        })
        .collect()
}

/// Whether a call's joined parameters or joined `this` differ from the callee's kinds (`differs`).
fn clashes(
    facts: &Facts,
    known: &FunctionKinds,
    params: &[Val],
    arguments: &[Val],
    this: &Val,
) -> bool {
    params
        .iter()
        .enumerate()
        .any(|(at, joined)| differs(facts, joined, known.params.get(at), arguments.get(at)))
        || differs(
            facts,
            &known.this.join(this),
            Some(&known.this),
            Some(this),
        )
}

/// Records the copy of `callee` a call at `site` may run as, where the callee has one to take (`copy_target`), once per
/// site: the clash of its kinds (`enter`) is what asks for it.
fn split_site(
    splits: &mut Vec<Specialized>,
    (program, bodies, facts): (&ResidualProgram, &Bodies, &Facts),
    callee: u32,
    site: Option<(u32, u32)>,
) {
    let Some((caller, pc)) = site else {
        return;
    };
    let Some((callee, maker)) = copy_target((program, bodies, facts), caller, callee) else {
        return;
    };
    let split = Specialized {
        caller,
        pc,
        callee,
        group: (caller, pc),
        argc: None,
        maker,
    };
    if !splits.contains(&split) {
        splits.push(split);
    }
}

/// How a call of `callee` from `caller` names the copy it may run as (`Specialized`, `Bodies::split_target`): a program
/// function, or a closure a copy makes, that is not the caller itself and may be copied (`Bodies::specializable`).
pub(in crate::aot::residual) fn copy_target(
    (program, bodies, facts): (
        &ResidualProgram,
        &crate::aot::residual::bodies::Bodies,
        &crate::aot::residual::heap::Facts,
    ),
    caller: u32,
    callee: u32,
) -> Option<(u32, Option<u32>)> {
    (caller != callee && bodies.specializable(program, callee, facts))
        .then(|| bodies.split_target(callee))
        .flatten()
}

/// The kinds a group of calls holds once one more call joins it: `this`, then the arguments (`undefined` past the
/// last), each joined with the call's own; `None` where a kind joins to `Top`.
fn fold_kinds(kinds: &[Val], this: &Val, arguments: &[Val]) -> Option<Vec<Val>> {
    let kind = |at: usize| match at {
        0 => this,
        at => arguments.get(at - 1).unwrap_or(&Val::Undefined),
    };
    (0..kinds.len().max(arguments.len() + 1))
        .map(|at| {
            let joined = kinds.get(at).unwrap_or(&Val::Undefined).join(kind(at));
            (joined != Val::Top).then_some(joined)
        })
        .collect()
}

/// A group of split sites: its callee, the argument count its sites pass (0 where the callee reads no arguments), its
/// kinds (`this`, then the arguments), and its first site.
type Group = (u32, usize, Vec<Val>, (u32, u32));

/// The group a call of `callee` joins: the first of its callee's groups that passes the call's count and whose kinds
/// the call folds into without `Top`, widened by the call; else a new group the call starts. The count is part of the
/// key, so a group never mixes counts. Returns the group's first site.
fn join_group(
    groups: &mut Vec<Group>,
    (callee, count, this, arguments, site): (u32, usize, &Val, &[Val], (u32, u32)),
) -> (u32, u32) {
    let joined = groups.iter_mut().find_map(|(group, passed, kinds, first)| {
        if *group != callee || *passed != count {
            return None;
        }
        let folded = fold_kinds(kinds, this, arguments)?;
        *kinds = folded;
        Some(*first)
    });
    joined.unwrap_or_else(|| {
        let kinds = std::iter::once(this.clone())
            .chain(arguments.iter().cloned())
            .collect();
        groups.push((callee, count, kinds, site));
        site
    })
}

/// Whether the call at `site` constructs: a call with no site (a forwarded or bound one) is taken as plain.
fn constructs(bodies: &crate::aot::residual::bodies::Bodies, site: Option<(u32, u32)>) -> bool {
    site.is_some_and(|(caller, pc)| {
        bodies
            .code(caller)
            .get(pc as usize)
            .is_some_and(|call| quench_runtime::staged::meaning::is_construct(*call))
    })
}

/// Whether `callee` makes a closure whose prototype two replacements set to different objects (`Facts::clashed`).
fn makes_clashed_class(
    bodies: &crate::aot::residual::bodies::Bodies,
    facts: &crate::aot::residual::heap::Facts,
    callee: u32,
) -> bool {
    bodies
        .made(callee)
        .iter()
        .any(|closure| facts.clashed.contains(closure))
}

/// Regroups the split sites of each callee that needs them this round: one whose parameters or `this` joined to `Top`
/// (its sites join by kinds), and one that reads its arguments and whose calls pass several counts (its sites join by
/// count, and by kinds within a count). A site joins the first group of its callee that holds its count and whose kinds
/// fold with its own without `Top`, else starts one. The callee then runs as one copy per group (`Specialized`).
fn group_sites(
    functions: &[Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (&ResidualProgram, &Bodies, &Facts),
    splits: &mut Vec<Specialized>,
) {
    let mut groups: Vec<Group> = Vec::new();
    let grouped: Vec<Specialized> = calls
        .iter()
        .filter_map(|call| {
            group_site(
                &mut groups,
                (functions, calls),
                (program, bodies, facts),
                call,
            )
        })
        .collect();
    let regrouped: Vec<(u32, Option<u32>)> = grouped
        .iter()
        .map(|split| (split.callee, split.maker))
        .collect();
    splits.retain(|split| !regrouped.contains(&(split.callee, split.maker)));
    for split in grouped {
        if !splits.contains(&split) {
            splits.push(split);
        }
    }
}

/// The copy one call site of a grouped callee takes (`group_sites`): none where the callee needs no copy, or none the call
/// site may take. A maker of a clashed class, or a `for-in`, runs as one copy per site; any other joins its group.
fn group_site(
    groups: &mut Vec<Group>,
    (functions, calls): (&[Option<FunctionKinds>], &[Call]),
    (program, bodies, facts): (&ResidualProgram, &Bodies, &Facts),
    (callee, arguments, this, site): &Call,
) -> Option<Specialized> {
    let (caller, pc) = (*site)?;
    let reads = bodies.reads_arguments(*callee);
    // A maker of a class whose prototype clashes, or a `for-in` (`enumerate`), runs as one copy per site: each makes
    // a class of its own, or enumerates its own literal's keys.
    let maker = makes_clashed_class(bodies, facts, *callee)
        || facts.replaces_prototypes(*callee)
        || bodies.enumerates(*callee);
    let needed = maker || clashing_callee(functions, *callee) || (reads && varies_by_count(calls, *callee));
    let (target, copy_maker) =
        copy_target((program, bodies, facts), caller, *callee).filter(|_| needed)?;
    let count = if reads { arguments.len() } else { 0 };
    let group = if maker {
        (caller, pc)
    } else {
        join_group(groups, (*callee, count, this, arguments, (caller, pc)))
    };
    let argc = reads.then(|| arguments.len() as u16);
    Some(Specialized {
        caller,
        pc,
        callee: target,
        group,
        argc,
        maker: copy_maker,
    })
}

/// Whether a callee's parameters or `this` joined to `Top`, which its sites must each take a copy for (`group_sites`).
fn clashing_callee(functions: &[Option<FunctionKinds>], callee: u32) -> bool {
    functions
        .get(callee as usize)
        .and_then(Option::as_ref)
        .is_some_and(|known| {
            known
                .params
                .iter()
                .chain([&known.this])
                .any(|kind| *kind == Val::Top)
        })
}

/// Whether the calls of a callee pass different argument counts.
fn varies_by_count(calls: &[Call], callee: u32) -> bool {
    let mut counts = calls
        .iter()
        .filter(|call| call.0 == callee)
        .map(|call| call.1.len());
    counts
        .next()
        .is_some_and(|first| counts.any(|count| count != first))
}
