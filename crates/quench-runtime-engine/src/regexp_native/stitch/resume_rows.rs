//! The resume rows of a stitched search: a row per choice point, then a row per repeat's
//! continuation and per lookahead's failure, each keyed by its kind and pc (`RowPlan::ids`).

use super::rows::{Planned, Target, row, test_code};
use super::*;
use quench_regexp::backtrack::UnitTest;

/// The resumes the program's instructions push, each with its row: a choice at every pc (a
/// split's alternative, a dispatch's branch, a loop's other way, a class's shorter match), then
/// a repeat's give-back or take-more after it and a lookahead's failure.
pub(super) fn resumes(plan: &NativePlan) -> Vec<(u8, u32, Planned)> {
    let choices = (0..plan.insts.len() as u32).map(|pc| {
        (
            codes::RESUME_CHOICE,
            pc,
            resume(codes::RESUME_CHOICE, 0, pc, [0; ROW_HOLE_COUNT], pc),
        )
    });
    let repeats = plan
        .insts
        .iter()
        .enumerate()
        .filter_map(|(repeat, inst)| repeat_resume(repeat as u32, inst));
    choices.chain(repeats).collect()
}

/// The resume of a repeat or lookahead instruction at `repeat`, if it pushes one.
fn repeat_resume(repeat: u32, inst: &Inst) -> Option<(u8, u32, Planned)> {
    let after = repeat + 1;
    match *inst {
        Inst::UnitRepeat {
            greedy: true,
            atomic: false,
            ..
        } => Some(greedy_resume(codes::RESUME_GREEDY, after)),
        Inst::UnitRepeat {
            test,
            greedy: false,
            ..
        } => Some(lazy_resume(codes::RESUME_LAZY, after, test)),
        Inst::UnitRepeatBack { greedy: true, .. } => {
            Some(greedy_resume(codes::RESUME_GREEDY_BACK, after))
        }
        Inst::UnitRepeatBack {
            test,
            greedy: false,
            ..
        } => Some(lazy_resume(codes::RESUME_LAZY_BACK, after, test)),
        Inst::Look { negative, end } => Some(look_resume(repeat, negative, end)),
        _ => None,
    }
}

/// A repeat's resume that gives back or takes one more unit, at the pc after the repeat.
fn greedy_resume(kind: u8, after: u32) -> (u8, u32, Planned) {
    (
        kind,
        after,
        resume(kind, 0, after, [0; ROW_HOLE_COUNT], after),
    )
}

/// A lazy repeat's resume that takes one more unit matching `test`, at the pc after the repeat.
fn lazy_resume(kind: u8, after: u32, test: UnitTest) -> (u8, u32, Planned) {
    let (test_kind, value) = test_code(test);
    (
        kind,
        after,
        resume(kind, test_kind, after, [value, 0, 0], after),
    )
}

/// A lookahead's failure resume, keyed by the lookahead's pc.
fn look_resume(look: u32, negative: bool, end: u32) -> (u8, u32, Planned) {
    (
        codes::RESUME_LOOK_FAIL,
        look,
        resume(
            codes::RESUME_LOOK_FAIL,
            u8::from(negative),
            look,
            [u64::from(end), 0, 0],
            end,
        ),
    )
}

/// A resume row of `kind` at `pc` that takes `taken`.
fn resume(kind: u8, second: u8, pc: u32, holes: [u64; ROW_HOLE_COUNT], taken: u32) -> Planned {
    row(
        (codes::RESUME, kind, second),
        pc,
        holes,
        Some(Target::Pc(taken)),
    )
}
