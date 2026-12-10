//! The driver of the kinds analysis: its host, the copy and body rounds, and the work budgets.
use super::*;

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
    // The throwing name reads are the rows that decode under a proof of the name (`is_load_name`).
    quench_runtime::staged::meaning_facts::is_load_name(instruction)
        && unbound(instruction.atom_index())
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
#[derive(Clone, Copy)]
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

/// The kinds of `program`, each call site whose arguments clash with the callee's others given a copy of the callee.
pub(super) fn analyze_copies(
    program: &mut ResidualProgram,
    host: Host,
) -> Result<Analysis, String> {
    crate::aot::residual::stdin_lines::begin(matches!(host, Host::Image { stdin_alone: true }));
    crate::aot::residual::heap::begin(matches!(host, Host::Engine));
    set_thresholds(program);
    crate::aot::residual::kinds::HOLDERS.with(|holders| holders.borrow_mut().clear());
    let instructions: usize = (0..program.function_count())
        .map(|index| program.function(index).instructions().count())
        .sum();
    fund(instructions);
    STATE_LIMIT.with(|limit| {
        limit.set(
            instructions as u64
                * quench_runtime::vm::tier_policy::RESIDUAL_STATE_VALUES_PER_INSTRUCTION,
        )
    });
    UNBOUND.with(|cell| *cell.borrow_mut() = crate::aot::residual::unbound_atoms(program));
    // A call site whose arguments clash with the callee's other calls gets a copy of the callee, and the program is
    // solved again: each round adds copies, so it ends within `MOST_COPIES`.
    let mut clones: Vec<crate::aot::residual::bodies::Specialized> = Vec::new();
    // Each `for-in` a solve proves enumerates a literal's keys unrolls, and the program is solved again.
    let mut enumerations: Vec<crate::aot::residual::enumerate::Enumeration> = Vec::new();
    // Each literal default a solve proves a callee overwrites first is dead, and the program is solved again.
    let mut overwrites: Vec<crate::aot::residual::overwritten::Overwritten> = Vec::new();
    // The enumerations a retry over more copies kept (`enumerate::carried`), and the function count their classes
    // were counted past, until the next bodies renumber them.
    let (mut carried, mut counted): (
        Vec<crate::aot::residual::enumerate::Enumeration>,
        Option<usize>,
    ) = (Vec::new(), None);
    // Why the solve before boxing declined, once it boxes.
    let mut unboxed: Option<String> = None;
    let first = loop {
        let mut splits = Vec::new();
        let bodies = crate::aot::residual::bodies::Bodies::of(program, &clones)
            .split_folded(program)
            .unrolled(program)
            .enumerated(program, &enumerations);
        if let Some(from) = counted.take() {
            crate::aot::residual::enumerate::renumbered(&mut enumerations, (from, bodies.count()));
            carried.clone_from(&enumerations);
        }
        let kept = crate::aot::residual::enumerate::carried(&bodies, &enumerations);
        let count = bodies.count();
        crate::aot::residual::enumerate::take();
        crate::aot::residual::overwritten::take();
        match analyze_bodies(program, bodies.overwriting(&overwrites), &mut splits) {
            Ok(analysis)
                if crate::aot::residual::enumerate::unrolled_as_proved(&analysis, &carried) =>
            {
                break analysis;
            }
            // A carried unroll the solve did not hold proven is proved again over these copies.
            Ok(_) => (enumerations.clear(), carried.clear()).1,
            Err(reason) if exhausted() && crate::aot::residual::dynamic::admitted() => {
                return Err(reason);
            }
            Err(_) if !exhausted() && proved(&mut enumerations, &mut overwrites) => {}
            Err(reason) => {
                splits.retain(|split| !clones.contains(split));
                let copies = crate::aot::residual::bodies::copies_of(&clones).len()
                    + crate::aot::residual::bodies::copies_of(&splits).len();
                // Where copies cannot make the kinds agree, the program is solved again from no copies with the
                // disagreements boxed (`dynamic`): its copies split only what boxing cannot join.
                let spent = exhausted() || splits.is_empty() || copies > MOST_COPIES;
                if spent && !crate::aot::residual::dynamic::admitted() {
                    crate::aot::residual::dynamic::admit(true);
                    unboxed = Some(reason);
                    (clones, enumerations, carried, overwrites, counted) =
                        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), None);
                    fund_at(
                        instructions,
                        quench_runtime::vm::tier_policy::RESIDUAL_BOXED_WORK_PER_INSTRUCTION,
                    );
                    continue;
                }
                if spent {
                    return Err(match unboxed.take() {
                        Some(unboxed) => format!("{unboxed}; boxed: {reason}"),
                        None => reason,
                    });
                }
                clones.extend(splits);
                // A copy renumbers the classes an enumeration names: the program's own keep theirs, shifted.
                (enumerations, counted) = (kept, Some(count));
            }
        }
    };
    // The solve over the unrolled bodies proves each enumerated class keeps its literal's keys; its classes are the
    // requesting solve's, as an unroll adds no literal.
    if !enumerations
        .iter()
        .all(|e| crate::aot::residual::enumerate::kept(&first.facts, e.class, &e.atoms))
    {
        return Err("a store adds a key to an object a for-in enumerated".into());
    }
    let reproved = crate::aot::residual::overwritten::take();
    if !overwrites.iter().all(|o| reproved.contains(o)) {
        return Err("a literal default the solve held dead no callee overwrote".into());
    }
    let mut solved = crate::aot::residual::refine::refined(
        program,
        (&clones, &enumerations, &overwrites),
        first,
    );
    crate::aot::residual::loop_version::summarize_all(
        (program, &solved.bodies),
        &mut solved.functions,
        &solved.facts,
    );
    crate::aot::residual::unread::fold_unread(program, &mut solved);
    // The joins past the solve (the emitter's) stop at thresholds again.
    WIDENING.with(|cell| cell.set(Widening::Every));
    solved.facts.restarts = crate::aot::residual::heap::assumed();
    Ok(solved)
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
) -> Result<Analysis, String> {
    let entry = module_body(program)?;
    let mut functions: Vec<Option<FunctionKinds>> = vec![None; bodies.count()];
    let params = vec![Val::Undefined; usize::from(program.function(entry as usize).params)];
    *functions.get_mut(entry as usize).ok_or("no module body")? =
        Some(FunctionKinds::called(params, Val::Undefined));
    let mut facts = crate::aot::residual::heap::Facts::new(bodies.count(), bodies.classes(), entry);
    crate::aot::residual::heap::share_prototypes(&mut facts, bodies.copy_origins());
    crate::aot::residual::stdin_lines::link(program, entry, &mut facts);
    let mut reach = Reach::default();
    let mut reuse = crate::aot::residual::reuse::Reuse::default();
    for round in 0..MOST_ROUNDS {
        reach.observe(round, functions.iter().flatten().count());
        reuse.observe(&facts, WIDENING.with(std::cell::Cell::get));
        let mut out = Out {
            calls: Vec::new(),
            facts: facts.clone(),
        };
        // A copy makes no closure, so it takes the maker of the function it copies (`Facts::bound`, `scopes`).
        for (copy, origin) in bodies.copy_origins() {
            out.facts.parents[copy] = facts.parents[origin];
        }
        let solved = solve_round(
            (program, &bodies),
            &mut functions,
            &facts,
            &mut out,
            &mut reuse,
            (splits, round < EXACT_ARGUMENT_ROUNDS),
        )?;
        let calls = std::mem::take(&mut out.calls);
        let entered = enter_calls(
            (program, &bodies, entry, &out.facts),
            &mut functions,
            calls,
            (splits, round < EXACT_ARGUMENT_ROUNDS),
            &mut reuse,
        )?;
        // Past the exact rounds, a clash that names a copy the bodies lack decides the retry over copies (`analyze`):
        // the rounds left would settle kinds it discards.
        if round >= EXACT_ARGUMENT_ROUNDS
            && bodies.lacks_copy(splits)
            && !crate::aot::residual::dynamic::admitted()
        {
            return Err("calls of a function clash: each site takes a copy".into());
        }
        let mut changed = solved || entered;
        crate::aot::residual::union::link_arrays(&functions, &mut out.facts);
        changed |= out.facts != facts;
        facts = out.facts;
        // The first fixpoint has joined every store: the rounds go on with absent fields read as `undefined`.
        if !changed && !facts.settled {
            facts.settled = true;
            continue;
        }
        if !changed {
            refused(&functions)?;
            crate::aot::residual::stdin_lines::confined(program, &bodies, &functions, &facts)?;
            crate::aot::residual::regions::mark_regions(program, &bodies, &mut functions, &facts);
            let tagged = crate::aot::residual::union::tagged(&functions, &facts);
            let closure_tags = closure_tags(&functions, &facts)?;
            return Ok(Analysis {
                entry,
                bodies,
                functions,
                facts,
                tagged,
                closure_tags,
                split_fields: std::cell::Cell::new(false),
            });
        }
    }
    // The refusals of the last round, where it holds any, name what kept the kinds from settling as well.
    refused(&functions)?;
    Err("the kinds did not settle".into())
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
