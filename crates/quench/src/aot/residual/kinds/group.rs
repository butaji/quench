//! Grouping the call sites of a solve by their callee and their argument kinds.
use super::*;
use quench_runtime::staged::meaning_facts::made_closure_function;

/// Joins `call`'s arguments and `this` into its callee's: whether they changed.
pub(super) fn enter(
    functions: &mut [Option<FunctionKinds>],
    (callee, arguments, this, site): Call,
    (program, bodies, facts): (
        &ResidualProgram,
        &crate::aot::residual::bodies::Bodies,
        &crate::aot::residual::heap::Facts,
    ),
    splits: &mut Vec<crate::aot::residual::bodies::Specialized>,
    exact: bool,
) -> Result<bool, String> {
    crate::aot::residual::stdin_lines::passed(arguments.iter().chain([&this]))?;
    let slot = functions
        .get_mut(callee as usize)
        .ok_or("a call to no function")?;
    let known = slot.get_or_insert_with(|| FunctionKinds::called(Vec::new(), Val::Unset));
    let params = joined_params(known, &arguments, exact, &facts.run.lattice);
    let clashes = clashes_with(facts, known, (&params, &arguments, &this));
    let split = site.filter(|_| clashes).and_then(|(caller, pc)| {
        Some((
            (caller, pc),
            copy_target((program, bodies, facts), caller, callee)?,
        ))
    });
    if let Some((at, target)) = split {
        record_split(splits, at, target);
    }
    let this = known.this.join(&this, &facts.run.lattice);
    let argc = known.argc.with(arguments.len());
    let plain = known.plain || !constructs(bodies, site);
    let changed =
        (&params, &this, argc, plain) != (&known.params, &known.this, known.argc, known.plain);
    (known.params, known.this, known.argc, known.plain) = (params, this, argc, plain);
    Ok(changed)
}

/// Records the copy of `callee` a call at `(caller, pc)` runs as, unless it is recorded.
fn record_split(
    splits: &mut Vec<crate::aot::residual::bodies::Specialized>,
    (caller, pc): (u32, u32),
    (callee, maker): (u32, Option<u32>),
) {
    let split = crate::aot::residual::bodies::Specialized {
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

/// The parameters a call's arguments join into `known`'s: a hull where `exact`, else a join.
fn joined_params(
    known: &FunctionKinds,
    arguments: &[Val],
    exact: bool,
    lattice: &Lattice,
) -> Vec<Val> {
    (0..arguments.len().max(known.params.len()))
        .map(|at| {
            let (param, argument) = (
                known.params.get(at).unwrap_or(&Val::Unset),
                &arguments.get(at).map_or(Val::Undefined, Val::as_word),
            );
            if exact {
                param.hull(argument, lattice)
            } else {
                param.join(argument, lattice)
            }
        })
        .collect()
}

/// Whether the joined `params` and `this` of `known` differ from its own where the call's arguments and `this`
/// differ from them (`differs`).
fn clashes_with(
    facts: &crate::aot::residual::heap::Facts,
    known: &FunctionKinds,
    (params, arguments, this): (&[Val], &[Val], &Val),
) -> bool {
    params
        .iter()
        .enumerate()
        .any(|(at, joined)| differs(facts, joined, known.params.get(at), arguments.get(at)))
        || differs(
            facts,
            &known.this.join(this, &facts.run.lattice),
            Some(&known.this),
            Some(this),
        )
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
pub(super) fn fold_kinds(
    kinds: &[Val],
    this: &Val,
    arguments: &[Val],
    lattice: &Lattice,
) -> Option<Vec<Val>> {
    let kind = |at: usize| match at {
        0 => this,
        at => arguments.get(at - 1).unwrap_or(&Val::Undefined),
    };
    (0..kinds.len().max(arguments.len() + 1))
        .map(|at| {
            let joined = kinds
                .get(at)
                .unwrap_or(&Val::Undefined)
                .join(kind(at), lattice);
            (joined != Val::Top).then_some(joined)
        })
        .collect()
}

/// A group of split sites: its callee, the argument count its sites pass (0 where the callee reads no arguments), its
/// kinds (`this`, then the arguments), and its first site.
pub(super) type Group = (u32, usize, Vec<Val>, (u32, u32));

/// The group a call of `callee` joins: the first of its callee's groups that passes the call's count and whose kinds
/// the call folds into without `Top`, widened by the call; else a new group the call starts. The count is part of the
/// key, so a group never mixes counts. Returns the group's first site.
pub(super) fn join_group(
    groups: &mut Vec<Group>,
    (callee, count, this, arguments, site): (u32, usize, &Val, &[Val], (u32, u32)),
    lattice: &Lattice,
) -> (u32, u32) {
    let joined = groups.iter_mut().find_map(|(group, passed, kinds, first)| {
        if *group != callee || *passed != count {
            return None;
        }
        let folded = fold_kinds(kinds, this, arguments, lattice)?;
        *kinds = folded;
        Some(*first)
    });
    joined.unwrap_or_else(|| {
        let kinds = std::iter::once(*this)
            .chain(arguments.iter().cloned())
            .collect();
        groups.push((callee, count, kinds, site));
        site
    })
}

/// Whether the call at `site` constructs: a call with no site (a forwarded or bound one) is taken as plain.
pub(super) fn constructs(
    bodies: &crate::aot::residual::bodies::Bodies,
    site: Option<(u32, u32)>,
) -> bool {
    site.is_some_and(|(caller, pc)| {
        bodies
            .code(caller)
            .get(pc as usize)
            .is_some_and(|call| quench_runtime::staged::meaning::is_construct(*call))
    })
}

/// Whether `callee` makes a closure whose prototype two replacements set to different objects (`Facts::clashed`).
pub(super) fn makes_clashed_class(
    bodies: &crate::aot::residual::bodies::Bodies,
    facts: &crate::aot::residual::heap::Facts,
    callee: u32,
) -> bool {
    bodies
        .made(callee)
        .iter()
        .any(|closure| facts.clashed.contains(closure))
}

/// What a site is grouped by, for every call of the round: the solve's functions, the callees whose calls pass several
/// counts, and the classes replaced by their prototypes.
struct SiteContext<'a> {
    functions: &'a [Option<FunctionKinds>],
    varying: quench_runtime::bitset::BitSet,
    replacing: quench_runtime::bitset::BitSet,
}

/// The copy a call site runs as, once grouped: its target callee, its group, its argument count and its maker. `None`
/// where the call needs no copy.
fn group_site(
    (program, bodies, facts): (
        &ResidualProgram,
        &crate::aot::residual::bodies::Bodies,
        &crate::aot::residual::heap::Facts,
    ),
    ctx: &SiteContext<'_>,
    groups: &mut Vec<Group>,
    (callee, arguments, this, site): &Call,
) -> Option<(u32, (u32, u32), Option<u16>, Option<u32>)> {
    let (caller, pc) = (*site)?;
    let reads = bodies.reads_arguments(*callee);
    // A maker of a class whose prototype clashes, or a `for-in` (`enumerate`), runs as one copy per site: each makes
    // a class of its own, or enumerates its own literal's keys.
    let maker = makes_clashed_class(bodies, facts, *callee)
        || ctx.replacing.contains(*callee as usize)
        || bodies.enumerates(*callee);
    let needed = maker
        || clashing_callee(ctx.functions, *callee)
        || (reads && ctx.varying.contains(*callee as usize));
    let (target, copy_maker) =
        copy_target((program, bodies, facts), caller, *callee).filter(|_| needed)?;
    let count = if reads { arguments.len() } else { 0 };
    let group = if maker {
        (caller, pc)
    } else {
        join_group(
            groups,
            (*callee, count, this, arguments, (caller, pc)),
            &facts.run.lattice,
        )
    };
    let argc = reads.then_some(arguments.len() as u16);
    Some((target, group, argc, copy_maker))
}

/// Whether `callee`'s parameters or `this` joined to `Top`: its sites join by kinds.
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

/// The callees whose `calls` pass several argument counts.
pub(super) fn varying_counts(calls: &[Call], functions: usize) -> quench_runtime::bitset::BitSet {
    let mut first: Vec<Option<usize>> = vec![None; functions];
    let mut varying = quench_runtime::bitset::BitSet::new(functions);
    for (callee, arguments, ..) in calls {
        match first.get_mut(*callee as usize) {
            Some(Some(count)) if *count != arguments.len() => {
                varying.insert(*callee as usize);
            }
            Some(slot @ None) => *slot = Some(arguments.len()),
            _ => {}
        }
    }
    varying
}

/// Regroups the split sites of each callee that needs them this round: one whose parameters or `this` joined to `Top`
/// (its sites join by kinds), and one that reads its arguments and whose calls pass several counts (its sites join by
/// count, and by kinds within a count). A site joins the first group of its callee that holds its count and whose kinds
/// fold with its own without `Top`, else starts one. The callee then runs as one copy per group (`Specialized`).
pub(super) fn group_sites(
    functions: &[Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (
        &ResidualProgram,
        &crate::aot::residual::bodies::Bodies,
        &crate::aot::residual::heap::Facts,
    ),
    splits: &mut Vec<crate::aot::residual::bodies::Specialized>,
) {
    let ctx = SiteContext {
        functions,
        varying: varying_counts(calls, bodies.count()),
        replacing: facts.replacing_classes(),
    };
    let mut groups: Vec<Group> = Vec::new();
    let mut grouped: Vec<crate::aot::residual::bodies::Specialized> = Vec::new();
    for call in calls {
        let Some((caller, pc)) = call.3 else { continue };
        let Some((target, group, argc, copy_maker)) =
            group_site((program, bodies, facts), &ctx, &mut groups, call)
        else {
            continue;
        };
        grouped.push(crate::aot::residual::bodies::Specialized {
            caller,
            pc,
            callee: target,
            group,
            argc,
            maker: copy_maker,
        });
    }
    regroup(splits, grouped);
}

/// Replaces the copies a callee had with the regrouped ones, each kept once.
fn regroup(
    splits: &mut Vec<crate::aot::residual::bodies::Specialized>,
    grouped: Vec<crate::aot::residual::bodies::Specialized>,
) {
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

/// The function a CommonJS wrapper's program makes and returns as its module body
/// (`host::shared_vm::commonjs::WRAPPER_PREFIX`); a program no wrapper made (an ES module, a Lua
/// chunk its front-end compiles whole) is its own body.
pub(super) fn module_body(program: &ResidualProgram) -> u32 {
    let code: Vec<WideInstruction> = program.function(0).instructions().collect();
    match code.as_slice() {
        [make, rest @ ..]
            if program.kind != quench_runtime::bytecode::ProgramKind::Module
                && rest
                    .iter()
                    .all(|i| is_load_const_opcode(*i) || is_return_opcode(*i)) =>
        {
            made_closure_function(*make).unwrap_or(0)
        }
        _ => 0,
    }
}
