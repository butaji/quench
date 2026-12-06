//! The analysis's driver: the budgets and thresholds a run sets, the solves repeated while they prove copies, enumerations
//! and dead defaults the program is solved again with, and the lowering that aligns layouts once (`lowered`).
use super::*;
use crate::aot::residual::{
    bodies::{self, Bodies, Specialized},
    enumerate::{self, Enumeration},
    loop_version,
    overwritten::{self, Overwritten},
    refine, stdin_lines,
};

/// What the solves so far proved, and the program is solved again with: copies of callees (`bodies::Specialized`), the
/// enumerations of `for-in` loops (`enumerate`), and literal defaults a callee overwrites first (`overwritten`).
#[derive(Default)]
struct Proofs {
    clones: Vec<Specialized>,
    enumerations: Vec<Enumeration>,
    overwrites: Vec<Overwritten>,
}

/// The int32 constants `program` compares a value with (an operand of a comparison jump): where a counter's growth
/// stops being proved, so the thresholds a widening bound stops at (`widened`). A constant the program only computes
/// with bounds nothing, and a bound that stopped at it would only cost the solve a round per constant.
fn compared_constants(program: &ResidualProgram) -> Vec<i64> {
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

/// Sets `THRESHOLDS` for a run over `program`: its int32 constants, and those it compares with.
fn set_thresholds(program: &ResidualProgram) {
    let all = program
        .constants
        .iter()
        .filter_map(|constant| match constant {
            Constant::Number(number) if is_int32(*number) => Some(*number as i64),
            _ => None,
        });
    let thresholds = [all.collect(), compared_constants(program)].map(|mut list: Vec<i64>| {
        list.sort_unstable();
        list.dedup();
        list
    });
    THRESHOLDS.with(|cell| *cell.borrow_mut() = thresholds);
}

/// The kinds of `program`, or why it is not residual: solved over its own instructions, then again over them with every
/// call of a small leaf closure the first solution names unfolded (`splice::unfolded`), where that solution holds.
/// `stdin_alone` is the build-time proof that standard input is the program's sole pending source (`stdin_lines`).
/// `aligned` reorders the fields of unions' classes so they share places (`union::align_fields`).
pub(in crate::aot::residual) fn analyze(
    program: &mut ResidualProgram,
    stdin_alone: bool,
) -> Result<Analysis, String> {
    stdin_lines::begin(stdin_alone);
    set_thresholds(program);
    set_budgets(program);
    UNBOUND.with(|cell| *cell.borrow_mut() = crate::aot::residual::unbound_atoms(program));
    let mut proofs = Proofs::default();
    let first = solve_proved(program, &mut proofs)?;
    check_proofs(&first, &proofs)?;
    let mut solved = refine::refined(
        program,
        (&proofs.clones, &proofs.enumerations, &proofs.overwrites),
        first,
    );
    loop_version::summarize_all(
        (program, &solved.bodies),
        &mut solved.functions,
        &solved.facts,
    );
    // The joins past the solve (the emitter's) stop at thresholds again.
    LATE_WIDENING.with(|cell| cell.set(false));
    Ok(solved)
}

/// Sets the work and state budgets of the solves over `program`: a value per instruction they may visit or hold
/// (`tier_policy::RESIDUAL_WORK_PER_INSTRUCTION`, `RESIDUAL_STATE_VALUES_PER_INSTRUCTION`).
fn set_budgets(program: &ResidualProgram) {
    let instructions: usize = (0..program.function_count())
        .map(|index| program.function(index).instructions().count())
        .sum();
    WORK_LEFT.with(|left| {
        left.set(
            instructions as u64 * quench_runtime::vm::tier_policy::RESIDUAL_WORK_PER_INSTRUCTION,
        )
    });
    STATE_LIMIT.with(|limit| {
        limit.set(
            instructions as u64
                * quench_runtime::vm::tier_policy::RESIDUAL_STATE_VALUES_PER_INSTRUCTION,
        )
    });
}

/// The first solve over the bodies the proofs allow, solved again as each failed solve or new proof adds one: a call site
/// whose arguments clash with the callee's other calls gets a copy of the callee, and each round adds copies, so it ends
/// within `MOST_COPIES`.
fn solve_proved(program: &mut ResidualProgram, proofs: &mut Proofs) -> Result<Analysis, String> {
    loop {
        let mut splits = Vec::new();
        let bodies = Bodies::of(program, &proofs.clones)
            .split_folded(program)
            .unrolled(program)
            .enumerated(program, &proofs.enumerations);
        enumerate::take();
        overwritten::take();
        match analyze_bodies(program, bodies.overwriting(&proofs.overwrites), &mut splits) {
            Ok(analysis) => return Ok(analysis),
            Err(reason) if exhausted() => return Err(reason),
            Err(_) if proved(&mut proofs.enumerations, &mut proofs.overwrites) => {}
            Err(reason) => add_copies(proofs, splits, reason)?,
        }
    }
}

/// Adds the copies a failed solve's clashing call sites split off (`splits`) to the proofs, unless they are known already
/// or the copies would pass `MOST_COPIES`, in which case the solve's `reason` stands. A copy renumbers the functions and
/// classes an enumeration names, so the enumerations start over.
fn add_copies(
    proofs: &mut Proofs,
    mut splits: Vec<Specialized>,
    reason: String,
) -> Result<(), String> {
    splits.retain(|split| !proofs.clones.contains(split));
    let copies = bodies::copies_of(&proofs.clones).len() + bodies::copies_of(&splits).len();
    if splits.is_empty() || copies > MOST_COPIES {
        return Err(reason);
    }
    proofs.clones.extend(splits);
    proofs.enumerations.clear();
    Ok(())
}

/// Whether the first solve over the unrolled bodies keeps what the proofs claim: each enumerated class keeps its literal's
/// keys (its classes are the requesting solve's, as an unroll adds no literal), and each literal default the solve held
/// dead a callee still overwrites.
fn check_proofs(first: &Analysis, proofs: &Proofs) -> Result<(), String> {
    if !proofs
        .enumerations
        .iter()
        .all(|e| enumerate::kept(&first.facts, e.class, &e.atoms))
    {
        return Err("a store adds a key to an object a for-in enumerated".into());
    }
    let reproved = overwritten::take();
    if !proofs.overwrites.iter().all(|o| reproved.contains(o)) {
        return Err("a literal default the solve held dead no callee overwrote".into());
    }
    Ok(())
}

/// Adds the enumerations and overwrites the last solve proved to `enumerations` and `overwrites`: whether it added one.
fn proved(
    enumerations: &mut Vec<crate::aot::residual::enumerate::Enumeration>,
    overwrites: &mut Vec<crate::aot::residual::overwritten::Overwritten>,
) -> bool {
    let mut added = proved_enumerations(enumerations);
    for overwrite in crate::aot::residual::overwritten::take() {
        if !overwrites.contains(&overwrite) {
            (overwrites.push(overwrite), added = true).1;
        }
    }
    added
}

/// Adds the enumerations the last solve proved (`enumerate::take`) to `enumerations`: whether it added one.
/// A later proof of a loop replaces an earlier one.
fn proved_enumerations(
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
    stdin_alone: bool,
    lower: impl Fn(&ResidualProgram, &Analysis) -> Result<T, String>,
) -> Result<T, String> {
    let mut program = specialized()?;
    let mut analysis = analyze(&mut program, stdin_alone)?;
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

/// Takes `values` from the analysis's work budget, or declines the compile once it is spent.
pub(super) fn spend(values: usize) -> Result<(), String> {
    WORK_LEFT.with(|left| match left.get().checked_sub(values as u64) {
        Some(rest) => Ok(left.set(rest)),
        None => {
            left.set(0);
            Err("the analysis spent its work budget".into())
        }
    })
}

/// Whether the analysis has spent its work budget (`spend`).
pub(in crate::aot::residual) fn exhausted() -> bool {
    WORK_LEFT.with(std::cell::Cell::get) == 0
}
