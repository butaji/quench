//! Entering each call into its callee's kinds, and grouping the split sites a callee needs (`Specialized`).
use super::*;

/// Joins `call`'s arguments and `this` into its callee's: whether they changed.
pub(in crate::aot::residual) fn enter(
    functions: &mut [Option<FunctionKinds>],
    (callee, arguments, this, site): Call,
    (program, bodies, facts): (
        &ResidualProgram,
        &super::super::bodies::Bodies,
        &super::super::heap::Facts,
    ),
    splits: &mut Vec<super::super::bodies::Specialized>,
    exact: bool,
) -> Result<bool, String> {
    super::super::stdin_lines::passed(arguments.iter().chain([&this]))?;
    let slot = functions
        .get_mut(callee as usize)
        .ok_or("a call to no function")?;
    let known = slot.get_or_insert_with(|| FunctionKinds::called(Vec::new(), Val::Unset));
    let params = joined_params(known, &arguments, exact);
    if let (true, Some((caller, pc))) = (clashes(known, &params, &arguments, &this), site) {
        let split = super::super::bodies::Specialized {
            caller,
            pc,
            callee,
            group: (caller, pc),
            argc: None,
        };
        if copyable((program, bodies, facts), caller, callee) && !splits.contains(&split) {
            splits.push(split);
        }
    }
    let this = known.this.join(&this);
    let argc = known.argc.with(arguments.len());
    let changed = params != known.params || this != known.this || argc != known.argc;
    (known.params, known.this, known.argc) = (params, this, argc);
    Ok(changed)
}

/// The parameters a call's arguments join into: each parameter's kind joined with the argument's word (`Val::as_word`,
/// `undefined` past the arguments), exactly where `exact` (`IntRange::join`), else widened (`Val::join`).
fn joined_params(known: &FunctionKinds, arguments: &[Val], exact: bool) -> Vec<Val> {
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

/// Whether a call's joined parameters or `this` clash with the callee's kinds, so the site could take a copy: an argument
/// that joins the parameter to no kind, where both are kinds, or a closure other than the one the callee's other calls pass
/// (a Static input: Futamura's residual is one per closure, so a class a maker builds from it is that closure's own).
/// `this` is an input as the arguments are.
fn clashes(known: &FunctionKinds, params: &[Val], arguments: &[Val], this: &Val) -> bool {
    params
        .iter()
        .enumerate()
        .any(|(at, joined)| differs(joined, known.params.get(at), arguments.get(at)))
        || differs(&known.this.join(this), Some(&known.this), Some(this))
}

/// Whether one input clashes with the kind it held before (`before`) and the one it holds now (`after`), `joined` being
/// their join.
fn differs(joined: &Val, before: Option<&Val>, after: Option<&Val>) -> bool {
    match (before, after) {
        (Some(Val::Closure(a)), Some(Val::Closure(b))) => a != b,
        (None | Some(Val::Unset | Val::Top), _) | (_, None | Some(Val::Unset | Val::Top)) => false,
        // A join the old analysis left at `Top` (an array union is that join, of several sites) splits the callee.
        _ => matches!(joined, Val::Top | Val::Arrays(_)),
    }
}

/// Whether a call of `callee` from `caller` may run as a copy of the callee (`Specialized`): a program function that is
/// not the caller itself, and may be copied (`Bodies::specializable`).
fn copyable(
    (program, bodies, facts): (
        &ResidualProgram,
        &super::super::bodies::Bodies,
        &super::super::heap::Facts,
    ),
    caller: u32,
    callee: u32,
) -> bool {
    caller != callee
        && (callee as usize) < program.function_count()
        && bodies.specializable(program, callee, facts)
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

/// Whether `callee` makes a closure whose prototype two replacements set to different objects (`Facts::clashed`).
fn makes_clashed_class(
    bodies: &super::super::bodies::Bodies,
    facts: &super::super::heap::Facts,
    callee: u32,
) -> bool {
    bodies.code(callee).iter().any(|instruction| {
        is_make_closure_opcode(*instruction) && facts.clashed.contains(&instruction.imm())
    })
}

/// Whether `callee`'s code reads its arguments (`ArgumentsLength`, `ArgumentGet`, a call that forwards them), so its
/// count is a fact of each copy.
fn reads_arguments(bodies: &super::super::bodies::Bodies, callee: u32) -> bool {
    bodies.code(callee).iter().any(|instruction| {
        is_arguments_length_opcode(*instruction)
            || is_argument_get_opcode(*instruction)
            || is_forwarding_call_opcode(*instruction)
    })
}

/// Regroups the split sites of each callee that needs them this round: one whose parameters or `this` joined to `Top`
/// (its sites join by kinds), and one that reads its arguments and whose calls pass several counts (its sites join by
/// count, and by kinds within a count). A site joins the first group of its callee that holds its count and whose kinds
/// fold with its own without `Top`, else starts one. The callee then runs as one copy per group (`Specialized`).
pub(in crate::aot::residual) fn group_sites(
    functions: &[Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (
        &ResidualProgram,
        &super::super::bodies::Bodies,
        &super::super::heap::Facts,
    ),
    splits: &mut Vec<super::super::bodies::Specialized>,
) {
    let mut groups: Vec<Group> = Vec::new();
    let grouped: Vec<super::super::bodies::Specialized> = calls
        .iter()
        .filter_map(|call| {
            split_site(
                functions,
                calls,
                (program, bodies, facts),
                &mut groups,
                call,
            )
        })
        .collect();
    let regrouped: Vec<u32> = grouped.iter().map(|split| split.callee).collect();
    splits.retain(|split| !regrouped.contains(&split.callee));
    for split in grouped {
        if !splits.contains(&split) {
            splits.push(split);
        }
    }
}

/// The split site a call makes, where its callee needs one this round (`group_sites`): a maker of a clashed class runs as
/// a copy of its own, and any other site joins the group its kinds fold into (`join_group`).
fn split_site(
    functions: &[Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (
        &ResidualProgram,
        &super::super::bodies::Bodies,
        &super::super::heap::Facts,
    ),
    groups: &mut Vec<Group>,
    (callee, arguments, this, site): &Call,
) -> Option<super::super::bodies::Specialized> {
    let (caller, pc) = (*site)?;
    let reads = reads_arguments(bodies, *callee);
    let maker = makes_clashed_class(bodies, facts, *callee);
    let needed = maker || clashing(functions, *callee) || (reads && varies(calls, *callee));
    if !needed || !copyable((program, bodies, facts), caller, *callee) {
        return None;
    }
    let count = if reads { arguments.len() } else { 0 };
    // A maker of a class whose prototype clashes runs as one copy per site: each makes a class of its own.
    let group = if maker {
        (caller, pc)
    } else {
        join_group(groups, (*callee, count, this, arguments, (caller, pc)))
    };
    let argc = reads.then(|| arguments.len() as u16);
    Some(super::super::bodies::Specialized {
        caller,
        pc,
        callee: *callee,
        group,
        argc,
    })
}

/// Whether a callee's parameters or `this` joined to `Top`.
fn clashing(functions: &[Option<FunctionKinds>], callee: u32) -> bool {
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

/// Whether the calls of `callee` pass several argument counts.
fn varies(calls: &[Call], callee: u32) -> bool {
    let mut counts = calls
        .iter()
        .filter(|call| call.0 == callee)
        .map(|call| call.1.len());
    counts
        .next()
        .is_some_and(|first| counts.any(|count| count != first))
}
