//! The driver of the kinds analysis: its host, the copy and body rounds, and the work budgets.
use super::*;

#[path = "analyze/copies.rs"]
mod copies;
use copies::analyze_copies;

/// The most specialized copies of callees (`bodies::Specialized`) a program takes: a program whose classes one maker
/// builds (`Class.create`) takes a copy of the maker per class, and of each per-site callee it passes them to.
pub(in crate::aot::residual) const MOST_COPIES: usize = 32;

/// The most passes over the program's functions before the analysis gives up.
pub(super) const MOST_ROUNDS: usize = 64;
/// The first rounds a parameter's kind joins its callers' arguments exactly (`IntRange::join`), so an argument the
/// caller's solution has narrowed keeps that range; past them the join widens (`Val::join`), which ends the rounds.
pub(super) const EXACT_ARGUMENT_ROUNDS: usize = 4;

std::thread_local! {
    /// The state values `analyze`'s solves may still visit before the compile declines
    /// (`tier_policy::RESIDUAL_WORK_PER_INSTRUCTION`).
    pub(super) static WORK_LEFT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
    /// The most state values one function's solve may hold, a value per slot per pc
    /// (`tier_policy::RESIDUAL_STATE_VALUES_PER_INSTRUCTION`).
    pub(super) static STATE_LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
    /// The thresholds a widening bound stops at (`widened`), sorted, by `Widening` stage, set by `analyze` for its
    /// run: every int32 constant of the program, the ones it compares a value with (`compared_constants`), none.
    pub(super) static THRESHOLDS: std::cell::RefCell<[Vec<i64>; WIDENING_STAGES]> =
        const { std::cell::RefCell::new([Vec::new(), Vec::new(), Vec::new()]) };
    /// The widening stage of the solve under way (`Reach::observe`).
    pub(super) static WIDENING: std::cell::Cell<Widening> = const { std::cell::Cell::new(Widening::Every) };
    /// The atoms of the names the program reads that no binding of the engine's realm holds (`crate::aot::residual::unbound`), set
    /// by `analyze` for its run: a read of one raises its ReferenceError, and `typeof` of one is `"undefined"`.
    pub(super) static UNBOUND: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether global name `atom` is one no binding of the engine's realm holds (`UNBOUND`).
pub(in crate::aot::residual) fn unbound(atom: u32) -> bool {
    UNBOUND.with(|cell| cell.borrow().contains(&atom))
}

/// Whether `instruction` reads a name no binding holds outside `typeof`: it raises that name's ReferenceError, and
/// nothing runs past it.
pub(in crate::aot::residual) fn raises_unbound(instruction: WideInstruction) -> bool {
    // The throwing name reads are the rows that decode under a proof of the name (`loaded_name_atom`).
    quench_runtime::staged::meaning_facts::loaded_name_atom(instruction).is_some_and(unbound)
}

/// The int32 constants `program` compares a value with (an operand of a comparison jump): where a counter's growth
/// stops being proved, so the thresholds a widening bound stops at (`widened`). A constant the program only computes
/// with bounds nothing, and a bound that stopped at it would only cost the solve a round per constant.
pub(super) fn compared_constants(program: &ResidualProgram) -> Vec<i64> {
    (0..program.function_count())
        .flat_map(|index| program.function(index).instructions().collect::<Vec<_>>())
        .filter(|instruction| instruction.op().value_step() == Some(ValueStep::CompareJump))
        .flat_map(|instruction| [instruction.operand_b(), instruction.operand_c()])
        .filter(|operand| operand.kind() == Some(OperandKind::Constant))
        .filter_map(
            |operand| match program.constants.get(usize::from(operand.payload())) {
                Some(Constant::Number(number)) if is_int32(*number) => Some(*number as i64),
                _ => None,
            },
        )
        .collect()
}

/// Where a widening bound stops (`widened`), by how many rounds the solve under way has run past the last one that
/// reached a new function (delayed widening with thresholds, then plain widening): at every int32 constant of the
/// program; past `tier_policy::RESIDUAL_THRESHOLD_ROUNDS`, only at the constants it compares with; past
/// `tier_policy::RESIDUAL_WIDTH_ROUNDS`, at no constant, a bound doubling its bits a join. The late stages also widen
/// what a function answers against its last answer (`solve_round`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::aot::residual) enum Widening {
    Every,
    Compared,
    Width,
}

/// The count of `Widening` stages, each with its thresholds.
pub(super) const WIDENING_STAGES: usize = Widening::Width as usize + 1;

/// Sets `THRESHOLDS` for a run over `program`: its int32 constants, and those it compares with.
pub(super) fn set_thresholds(program: &ResidualProgram) {
    let all = program
        .constants
        .iter()
        .filter_map(|constant| match constant {
            Constant::Number(number) if is_int32(*number) => Some(*number as i64),
            _ => None,
        });
    let thresholds =
        [all.collect(), compared_constants(program), Vec::new()].map(|mut list: Vec<i64>| {
            list.sort_unstable();
            list.dedup();
            list
        });
    THRESHOLDS.with(|cell| *cell.borrow_mut() = thresholds);
}

/// What runs a residual image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::aot::residual) enum Host {
    /// An image of its own (`quench compile`), after which nothing runs; `stdin_alone` is the build-time proof that
    /// standard input is the program's sole pending source (`stdin_lines`).
    Image { stdin_alone: bool },
    /// This process, whose engine runs the program again where a fact the analysis assumed fails its check
    /// (`fallback`).
    Engine,
}

/// The kinds of `program`, or why it is not residual: solved over its own instructions, then again
/// over them with every call of a small leaf closure the first solution names unfolded
/// (`splice::unfolded`), where that solution holds, for the run `host` makes of its image.
pub(in crate::aot::residual) fn analyze(
    program: &mut ResidualProgram,
    host: Host,
) -> Result<Analysis, String> {
    crate::aot::residual::dynamic::admit(false);
    analyze_copies(program, host)
}

/// Adds the enumerations and overwrites the last solve proved to `enumerations` and `overwrites`: whether it added one.
pub(super) fn proved(
    enumerations: &mut Vec<crate::aot::residual::enumerate::Enumeration>,
    overwrites: &mut Vec<crate::aot::residual::overwritten::Overwritten>,
) -> bool {
    let mut added = proved_enumerations(enumerations);
    for overwrite in crate::aot::residual::overwritten::take() {
        if !overwrites.contains(&overwrite) {
            overwrites.push(overwrite);
            added = true;
        }
    }
    added
}

/// Adds the enumerations the last solve proved (`enumerate::take`) to `enumerations`: whether it added one.
/// A later proof of a loop replaces an earlier one.
pub(super) fn proved_enumerations(
    enumerations: &mut Vec<crate::aot::residual::enumerate::Enumeration>,
) -> bool {
    let mut added = false;
    for enumeration in crate::aot::residual::enumerate::take() {
        let held = enumerations
            .iter_mut()
            .find(|e| (e.function, e.pc) == (enumeration.function, enumeration.pc));
        match held {
            Some(held) if *held == enumeration => {}
            Some(held) => (*held, added) = (enumeration, true),
            None => (enumerations.push(enumeration), added = true).1,
        }
    }
    added
}

/// `lower` of the analysis of the program `specialized` makes. Where the lowering declines a union whose classes keep
/// a field at different places, the same analysis lowers again with its layouts aligned (`union::align_fields`): the
/// layout is the one fact the alignment changes, so no solve runs twice. A program that lowers as it is keeps its
/// layout.
pub(in crate::aot::residual) fn lowered<T>(
    specialized: impl FnOnce() -> Result<ResidualProgram, String>,
    host: Host,
    lower: impl Fn(&ResidualProgram, &Analysis) -> Result<T, String>,
) -> Result<T, String> {
    let mut program = specialized()?;
    let mut analysis = analyze(&mut program, host)?;
    match lower(&program, &analysis) {
        // A lowering that found a split field (`Analysis::split_fields`) asks for aligned layouts.
        Err(_) if analysis.split_fields.get() => {
            crate::aot::residual::union::align_fields(&mut analysis.facts, &analysis.functions);
            analysis.split_fields.set(false);
            lower(&program, &analysis)
        }
        built => built,
    }
}

/// Unsets the parameters and `this` of each function but the entry that no call of the round targets: a call that a
/// split moved to a copy no longer joins into it, so its join holds no stale kind. A function with calls keeps its
/// joins (`enter`), which only grow.
pub(super) fn reset_uncalled(
    functions: &mut [Option<FunctionKinds>],
    entry: u32,
    called: &[u32],
) -> bool {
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
    bodies: crate::aot::residual::bodies::Bodies,
    splits: &mut Vec<crate::aot::residual::bodies::Specialized>,
    run: &std::rc::Rc<crate::aot::residual::heap::Run>,
) -> Result<Analysis, String> {
    let entry = module_body(program);
    let (mut functions, mut facts) = entry_state(program, &bodies, (entry, run.clone()))?;
    let mut reach = Reach::default();
    let mut reuse = crate::aot::residual::reuse::Reuse::default();
    for round in 0..MOST_ROUNDS {
        reach.observe(round, functions.iter().flatten().count());
        reuse.observe(&facts, WIDENING.with(std::cell::Cell::get));
        let exact = round < EXACT_ARGUMENT_ROUNDS;
        let (mut out, solved) = body_round(
            (program, &bodies, entry),
            &mut functions,
            &facts,
            (splits, &mut reuse),
            exact,
        )?;
        check_clash(&bodies, splits, exact)?;
        crate::aot::residual::union::link_arrays(&functions, &mut out.facts);
        let changed = solved || out.facts != facts;
        facts = out.facts;
        // The first fixpoint has joined every store: the rounds go on with absent fields read as `undefined`.
        if !changed && !facts.settled {
            facts.settled = true;
            continue;
        }
        if !changed {
            return settle(program, bodies, functions, facts, entry);
        }
    }
    // The refusals of the last round, where it holds any, name what kept the kinds from settling as well.
    refused(&functions)?;
    Err("the kinds did not settle".into())
}

/// Past the exact rounds, a clash that names a copy the bodies lack decides the retry over copies (`analyze`): the
/// rounds left would settle kinds it discards.
fn check_clash(
    bodies: &crate::aot::residual::bodies::Bodies,
    splits: &[crate::aot::residual::bodies::Specialized],
    exact: bool,
) -> Result<(), String> {
    if !exact && bodies.lacks_copy(splits) && !crate::aot::residual::dynamic::admitted() {
        return Err("calls of a function clash: each site takes a copy".into());
    }
    Ok(())
}

/// The functions and facts a body solve starts from: the module body's kinds, and the program's heap facts with its
/// prototypes shared and its stdin lines linked.
fn entry_state(
    program: &ResidualProgram,
    bodies: &crate::aot::residual::bodies::Bodies,
    (entry, run): (u32, std::rc::Rc<crate::aot::residual::heap::Run>),
) -> Result<
    (
        Vec<Option<FunctionKinds>>,
        crate::aot::residual::heap::Facts,
    ),
    String,
> {
    let mut functions: Vec<Option<FunctionKinds>> = vec![None; bodies.count()];
    let params = vec![Val::Undefined; usize::from(program.function(entry as usize).params)];
    *functions.get_mut(entry as usize).ok_or("no module body")? =
        Some(FunctionKinds::called(params, Val::Undefined));
    let mut facts =
        crate::aot::residual::heap::Facts::new(bodies.count(), bodies.classes(), entry, run);
    crate::aot::residual::heap::share_prototypes(&mut facts, bodies.copy_origins());
    crate::aot::residual::stdin_lines::link(program, entry, &mut facts);
    Ok((functions, facts))
}

/// One round of a body solve: the bodies solved over `facts` (`solve_round`), then their calls entered (`enter_calls`).
/// Returns the round's facts out and whether either step changed a kind. A copy takes the maker of the function it
/// copies (`Facts::bound`, `scopes`).
fn body_round(
    (program, bodies, entry): (&ResidualProgram, &crate::aot::residual::bodies::Bodies, u32),
    functions: &mut [Option<FunctionKinds>],
    facts: &crate::aot::residual::heap::Facts,
    (splits, reuse): (
        &mut Vec<crate::aot::residual::bodies::Specialized>,
        &mut crate::aot::residual::reuse::Reuse,
    ),
    exact: bool,
) -> Result<(Out, bool), String> {
    let mut out = Out {
        calls: Vec::new(),
        facts: facts.clone(),
    };
    for (copy, origin) in bodies.copy_origins() {
        out.facts.parents[copy] = facts.parents[origin];
    }
    let solved = solve_round(
        (program, bodies),
        functions,
        facts,
        &mut out,
        reuse,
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
    Ok((out, solved || entered))
}

/// The analysis of a settled body solve: the refusals and the stdin, region, union and closure checks it owes.
fn settle(
    program: &ResidualProgram,
    bodies: crate::aot::residual::bodies::Bodies,
    mut functions: Vec<Option<FunctionKinds>>,
    facts: crate::aot::residual::heap::Facts,
    entry: u32,
) -> Result<Analysis, String> {
    refused(&functions)?;
    crate::aot::residual::stdin_lines::confined(program, &bodies, &functions, &facts)?;
    crate::aot::residual::regions::mark_regions(program, &bodies, &mut functions, &facts);
    let tagged = crate::aot::residual::union::tagged(&functions, &facts);
    let closure_tags = closure_tags(&functions, &facts)?;
    Ok(Analysis {
        entry,
        bodies,
        functions,
        facts,
        tagged,
        closure_tags,
        split_fields: std::cell::Cell::new(false),
    })
}

/// Takes `values` from the analysis's work budget, or declines the compile once it is spent.
pub(super) fn spend(values: usize) -> Result<(), String> {
    WORK_LEFT.with(|left| match left.get().checked_sub(values as u64) {
        Some(rest) => {
            let _: () = left.set(rest);
            Ok(())
        }
        None => {
            left.set(0);
            Err("the analysis spent its work budget".into())
        }
    })
}

/// Sets the work budget of a solve over `instructions` bytecodes (`tier_policy::RESIDUAL_WORK_PER_INSTRUCTION`).
pub(in crate::aot::residual) fn fund(instructions: usize) {
    fund_at(
        instructions,
        quench_runtime::vm::tier_policy::RESIDUAL_WORK_PER_INSTRUCTION,
    );
}

/// Sets the work budget of a solve over `instructions` bytecodes at `per_instruction` units each.
pub(super) fn fund_at(instructions: usize, per_instruction: u64) {
    WORK_LEFT.with(|left| left.set(instructions as u64 * per_instruction));
}

/// Whether the analysis has spent its work budget (`spend`).
pub(in crate::aot::residual) fn exhausted() -> bool {
    WORK_LEFT.with(std::cell::Cell::get) == 0
}

/// Every refusal of the settled `functions` at once (`FunctionKinds::refusals`), so one compile names each blocker.
pub(super) fn refused(functions: &[Option<FunctionKinds>]) -> Result<(), String> {
    let refusals: Vec<&str> = functions
        .iter()
        .flatten()
        .flat_map(|kinds| kinds.refusals.iter().map(String::as_str))
        .collect();
    match refusals.is_empty() {
        true => Ok(()),
        false => Err(refusals.join("; ")),
    }
}
