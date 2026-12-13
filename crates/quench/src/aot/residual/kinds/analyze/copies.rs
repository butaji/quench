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

/// What a failed solve leaves its retry (`retry_solve`): the splits it named, the enumerations the round kept, and the
/// function count they were counted past.
type Retry = (
    Vec<crate::aot::residual::bodies::Specialized>,
    Vec<crate::aot::residual::enumerate::Enumeration>,
    usize,
);

impl Rounds {
    /// Adds the enumerations and overwrites the last solve proved (`proved`): whether it added one.
    fn proved(&mut self) -> bool {
        proved(&mut self.enumerations, &mut self.overwrites)
    }
}

/// The run of an image `host` runs over `program`, which every solve of it shares: its instruction count and work
/// budget, its unbound names and its lattice.
fn begin_solve(
    program: &mut ResidualProgram,
    host: Host,
) -> std::rc::Rc<crate::aot::residual::heap::Run> {
    crate::aot::residual::kinds::HOLDERS.with(|holders| holders.borrow_mut().clear());
    let instructions: usize = (0..program.function_count())
        .map(|index| program.function(index).instructions().count())
        .sum();
    let unbound = crate::aot::residual::unbound_atoms(program);
    crate::aot::residual::heap::Run::of(host, instructions, unbound, Lattice::of(program))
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
    let run = begin_solve(program, host);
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
            Err(reason) if run.exhausted() && run.lattice.boxes() => {
                return Err(reason);
            }
            Err(_) if !run.exhausted() && rounds.proved() => {}
            Err(reason) => retry_solve(&mut rounds, (splits, kept, count), reason, &run)?,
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
    (mut splits, kept, count): Retry,
    reason: String,
    run: &crate::aot::residual::heap::Run,
) -> Result<(), String> {
    splits.retain(|split| !rounds.clones.contains(split));
    let copies = crate::aot::residual::bodies::copies_of(&rounds.clones).len()
        + crate::aot::residual::bodies::copies_of(&splits).len();
    let spent = run.exhausted() || splits.is_empty() || copies > MOST_COPIES;
    if spent && !run.lattice.boxes() {
        run.lattice.admit_boxes();
        *rounds = Rounds {
            unboxed: Some(reason),
            ..Rounds::default()
        };
        run.fund_at(
            run.instructions,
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
    solved.facts.run.lattice.set_stage(Widening::Every);
    solved.facts.restarts = solved.facts.run.assumed();
    Ok(solved)
}
