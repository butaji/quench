//! The copies a program's kinds are solved over (`analyze_copies`): a call site whose arguments clash with its callee's
//! other calls gets a copy of the callee, each `for-in` a solve proves unrolls, and each literal default a callee
//! overwrites is dead, and the program is solved again until its rounds settle or are spent (`retry_solve`).
use super::*;

/// The state a solve round carries into the next (`analyze_copies`): the copies, the enumerations and the literal
/// defaults the program is solved over, the enumerations a retry keeps, and why the solve before boxing declined.
#[derive(Default)]
struct Rounds {
    clones: Vec<crate::aot::residual::bodies::Specialized>,
    enumerations: Vec<crate::aot::residual::enumerate::Enumeration>,
    carried: Vec<crate::aot::residual::enumerate::Enumeration>,
    overwrites: Vec<crate::aot::residual::overwritten::Overwritten>,
    /// The function count the enumerations' classes were counted past, until the next bodies renumber them.
    counted: Option<usize>,
    unboxed: Option<String>,
}

/// Sets the solve's run-wide state from `program` (the unbound state, the thresholds, the work budget), and returns the
/// program's instruction count and the run of an image `host` runs, which every solve of it shares.
fn begin_solve(
    program: &mut ResidualProgram,
    host: Host,
) -> (usize, std::rc::Rc<crate::aot::residual::heap::Run>) {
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
    (instructions, crate::aot::residual::heap::Run::of(host))
}

/// The bodies of the next round over `rounds`' copies and enumerations, with the enumerations a retry keeps and the
/// function count they were counted past.
fn bodies_of_round(
    program: &mut ResidualProgram,
    rounds: &mut Rounds,
) -> (
    crate::aot::residual::bodies::Bodies,
    Vec<crate::aot::residual::enumerate::Enumeration>,
    usize,
) {
    let bodies = crate::aot::residual::bodies::Bodies::of(program, &rounds.clones)
        .split_folded(program)
        .unrolled(program)
        .enumerated(program, &rounds.enumerations);
    if let Some(from) = rounds.counted.take() {
        crate::aot::residual::enumerate::renumbered(
            &mut rounds.enumerations,
            (from, bodies.count()),
        );
        rounds.carried.clone_from(&rounds.enumerations);
    }
    let kept = crate::aot::residual::enumerate::carried(&bodies, &rounds.enumerations);
    let count = bodies.count();
    crate::aot::residual::enumerate::take();
    crate::aot::residual::overwritten::take();
    (bodies, kept, count)
}

/// The kinds of `program`, each call site whose arguments clash with the callee's others given a copy of the callee.
pub(super) fn analyze_copies(
    program: &mut ResidualProgram,
    host: Host,
) -> Result<Analysis, String> {
    let (instructions, run) = begin_solve(program, host);
    // A call site whose arguments clash with the callee's other calls gets a copy of the callee, and the program is
    // solved again: each round adds copies, so it ends within `MOST_COPIES`.
    let mut rounds = Rounds::default();
    let first = loop {
        let mut splits = Vec::new();
        let (bodies, kept, count) = bodies_of_round(program, &mut rounds);
        match analyze_bodies(
            program,
            bodies.overwriting(&rounds.overwrites),
            &mut splits,
            &run,
        ) {
            Ok(analysis)
                if crate::aot::residual::enumerate::unrolled_as_proved(
                    &analysis,
                    &rounds.carried,
                ) =>
            {
                break analysis;
            }
            // A carried unroll the solve did not hold proven is proved again over these copies.
            Ok(_) => {
                rounds.enumerations.clear();
                rounds.carried.clear();
            }
            Err(reason) if exhausted() && crate::aot::residual::dynamic::admitted() => {
                return Err(reason);
            }
            Err(_) if !exhausted() && proved(&mut rounds.enumerations, &mut rounds.overwrites) => {}
            Err(reason) => retry_solve(&mut rounds, splits, kept, count, reason, instructions)?,
        }
    };
    finish(program, first, rounds)
}

/// The next round after a solve the kinds did not settle (`analyze_copies`): the splits it names become copies, or the
/// program is solved again from no copies with the disagreements boxed (`dynamic`), or the refusal stands. Where copies
/// cannot make the kinds agree, the program is solved again from no copies with the disagreements boxed (`dynamic`):
/// its copies split only what boxing cannot join.
fn retry_solve(
    rounds: &mut Rounds,
    mut splits: Vec<crate::aot::residual::bodies::Specialized>,
    kept: Vec<crate::aot::residual::enumerate::Enumeration>,
    count: usize,
    reason: String,
    instructions: usize,
) -> Result<(), String> {
    splits.retain(|split| !rounds.clones.contains(split));
    let copies = crate::aot::residual::bodies::copies_of(&rounds.clones).len()
        + crate::aot::residual::bodies::copies_of(&splits).len();
    let spent = exhausted() || splits.is_empty() || copies > MOST_COPIES;
    if spent && !crate::aot::residual::dynamic::admitted() {
        crate::aot::residual::dynamic::admit(true);
        *rounds = Rounds {
            unboxed: Some(reason),
            ..Rounds::default()
        };
        fund_at(
            instructions,
            quench_runtime::vm::tier_policy::RESIDUAL_BOXED_WORK_PER_INSTRUCTION,
        );
        return Ok(());
    }
    if spent {
        return Err(match rounds.unboxed.take() {
            Some(unboxed) => format!("{unboxed}; boxed: {reason}"),
            None => reason,
        });
    }
    rounds.clones.extend(splits);
    // A copy renumbers the classes an enumeration names: the program's own keep theirs, shifted.
    rounds.enumerations = kept;
    rounds.counted = Some(count);
    Ok(())
}

/// The analysis of the solve that settled over `rounds`' copies: each enumeration and literal default it kept proved,
/// then the solved kinds' summaries, unread folds and joins.
fn finish(
    program: &mut ResidualProgram,
    first: Analysis,
    rounds: Rounds,
) -> Result<Analysis, String> {
    // The solve over the unrolled bodies proves each enumerated class keeps its literal's keys; its classes are the
    // requesting solve's, as an unroll adds no literal.
    if !rounds
        .enumerations
        .iter()
        .all(|e| crate::aot::residual::enumerate::kept(&first.facts, e.class, &e.atoms))
    {
        return Err("a store adds a key to an object a for-in enumerated".into());
    }
    let reproved = crate::aot::residual::overwritten::take();
    if !rounds.overwrites.iter().all(|o| reproved.contains(o)) {
        return Err("a literal default the solve held dead no callee overwrote".into());
    }
    let mut solved = crate::aot::residual::refine::refined(
        program,
        (&rounds.clones, &rounds.enumerations, &rounds.overwrites),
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
    solved.facts.restarts = solved.facts.run.assumed();
    Ok(solved)
}
