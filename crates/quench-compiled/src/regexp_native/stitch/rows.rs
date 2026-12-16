//! The rows a regexp program's stitch places: each instruction's row (its shape's codes, operand
//! holes and taken successor), each resume's row, and the enter, backtrack, restart and leaf
//! rows that bracket them. The parent module places them and fills the program record.

use crate::compiled::stitcher;
use crate::compiled::wasm_stitch::HIGH_HALF_SHIFT;
use quench_bjit::padded_holes;
use quench_bjit::regexp::{self as codes, RegexpCode};
use quench_regexp::backtrack::native::NativePlan;
use quench_regexp::backtrack::{Inst, UnitTest, repeat_shape};

use super::{ROW_HOLE_COUNT, look_of, mark_slot, resume_slot, test_code};

/// One placed row: a library row by its codes or a routine, its holes (the program's address, the
/// row's pc, its operands) and the target its taken successor is.
pub(super) type Planned = stitcher::Planned<String, Target>;

#[derive(Clone, Copy)]
pub(super) enum Target {
    Pc(u32),
    Restart,
}

/// The row of a target: the pc's row (after the enter row), or the restart row.
impl stitcher::Resolve<RowPlan> for Target {
    fn resolve(self, rows: &RowPlan) -> usize {
        match self {
            Target::Pc(pc) => 1 + pc as usize,
            Target::Restart => rows.restart_row,
        }
    }
}

/// The rows of a search, in the order `stitch` places them, and where each kind sits.
pub(super) struct RowPlan {
    pub(super) planned: Vec<Planned>,
    pub(super) backtrack: usize,
    pub(super) restart_row: usize,
    pub(super) first_resume: usize,
    pub(super) ids: Vec<usize>,
    pub(super) fail: usize,
    pub(super) overflow: usize,
}

fn row(
    (kind, first, second): RegexpCode,
    pc: u32,
    [first_hole, second_hole, third_hole]: [u64; ROW_HOLE_COUNT],
    taken: Option<Target>,
) -> Planned {
    Planned {
        stencil: codes::regexp_name((kind, first, second)),
        holes: padded_holes([0, u64::from(pc), first_hole, second_hole, third_hole]),
        taken,
    }
}

/// A row named outright, with no operands and no taken successor: a leaf of the search.
fn leaf_row(name: &str, pc: u32) -> Planned {
    Planned {
        stencil: name.to_string(),
        holes: padded_holes([0, u64::from(pc)]),
        taken: None,
    }
}

/// The row of an instruction whose only operand is `operand` and which takes no branch.
fn operand_row(code: u8, operand: u32, pc: u32) -> Planned {
    row((code, 0, 0), pc, [u64::from(operand), 0, 0], None)
}

/// The row of an instruction matching one unit, forward or backward (`family`).
fn unit_test_row(family: u8, test: UnitTest, pc: u32) -> Planned {
    let (kind, value) = test_code(test);
    row((family, kind, 0), pc, [value, 0, 0], None)
}

/// The row of a repeat of one unit test: its family, the test's kind, the shape and the bounds.
fn repeat_row(family: u8, test: UnitTest, shape: u8, min: u32, max: u32, pc: u32) -> Planned {
    let (kind, value) = test_code(test);
    row(
        (family, kind, shape),
        pc,
        [value, u64::from(min), u64::from(max)],
        None,
    )
}

/// The taken successor of a row that continues at the instruction `target`.
fn pc_taken(target: u32) -> Option<Target> {
    Some(Target::Pc(target))
}

/// The row of the instruction at `pc`: its shape's codes and operands, and the pc it takes.
fn instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Unit(_)
        | Inst::UnitBack(_)
        | Inst::UnitRepeat { .. }
        | Inst::UnitRepeatBack { .. } => unit_instruction(plan, pc),
        Inst::Assert(test) => row(
            (
                codes::ASSERT,
                test.assertion.code(),
                u8::from(test.multiline) | u8::from(test.word_ignore_case) << 1,
            ),
            pc,
            [0; ROW_HOLE_COUNT],
            None,
        ),
        Inst::Match => leaf_row("leave_regexp_match", pc),
        _ => flow_instruction(plan, looks, pc),
    }
}

/// The row of a unit instruction at `pc` (`instruction`): one unit, or a repeat of one.
fn unit_instruction(plan: &NativePlan, pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Unit(test) => unit_test_row(codes::UNIT, test, pc),
        Inst::UnitBack(test) => unit_test_row(codes::UNIT_BACK, test, pc),
        Inst::UnitRepeat {
            test,
            min,
            max,
            greedy,
            atomic,
        } => repeat_row(
            codes::UNIT_REPEAT,
            test,
            repeat_shape(greedy, atomic),
            min,
            max,
            pc,
        ),
        Inst::UnitRepeatBack {
            test,
            min,
            max,
            greedy,
        } => repeat_row(
            codes::UNIT_REPEAT_BACK,
            test,
            u8::from(greedy),
            min,
            max,
            pc,
        ),
        _ => unreachable!("a unit instruction"),
    }
}

/// The row of a branch, loop or jump instruction at `pc` (`instruction`).
fn flow_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Split { .. } | Inst::GuardedSplit { .. } | Inst::Dispatch { .. } | Inst::Jump(_) => {
            branch_instruction(plan, pc)
        }
        Inst::LoopInit { .. }
        | Inst::LoopHead { .. }
        | Inst::LoopIterate { .. }
        | Inst::EmptyCheck { .. }
        | Inst::LoopTail { .. } => loop_instruction(plan, pc),
        _ => capture_instruction(plan, looks, pc),
    }
}

/// The row of a split, dispatch or jump at `pc` (`flow_instruction`): where it continues, and
/// the alternative a backtrack takes.
fn branch_instruction(plan: &NativePlan, pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Split { alternative } => operand_row(codes::SPLIT, alternative, pc),
        Inst::GuardedSplit { alternative, guard } => row(
            (codes::GUARDED_SPLIT, 0, 0),
            pc,
            [u64::from(alternative), u64::from(guard), 0],
            pc_taken(alternative),
        ),
        Inst::Dispatch { table } => operand_row(codes::DISPATCH, table, pc),
        Inst::Jump(target) => row(
            (codes::JUMP, 0, 0),
            pc,
            [0; ROW_HOLE_COUNT],
            pc_taken(target),
        ),
        _ => unreachable!("a branch instruction"),
    }
}

/// The row of a loop's counter, head, iteration, empty check or tail at `pc` (`flow_instruction`).
fn loop_instruction(plan: &NativePlan, pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::LoopInit { counter } => operand_row(codes::LOOP_INIT, counter, pc),
        Inst::LoopHead {
            counter,
            min,
            max,
            greedy,
            exit,
        } => row(
            (codes::LOOP_HEAD, u8::from(greedy), 0),
            pc,
            [
                u64::from(counter),
                u64::from(min) << HIGH_HALF_SHIFT | u64::from(max),
                u64::from(exit),
            ],
            pc_taken(exit),
        ),
        Inst::LoopIterate { start } => operand_row(codes::LOOP_ITERATE, start, pc),
        Inst::EmptyCheck { start } => operand_row(codes::EMPTY_CHECK, start, pc),
        Inst::LoopTail {
            counter,
            start,
            min,
            head,
        } => row(
            (codes::LOOP_TAIL, 0, 0),
            pc,
            [
                u64::from(counter) << HIGH_HALF_SHIFT | u64::from(start),
                u64::from(min),
                u64::from(head),
            ],
            pc_taken(head),
        ),
        _ => unreachable!("a loop instruction"),
    }
}

/// The row of a capture instruction at `pc` (`flow_instruction`): a group's open or close, or
/// a reset of captures.
fn capture_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::CaptureOpen {
            temporary,
            count,
            restores,
        } => row(
            (codes::CAPTURE_OPEN, u8::from(restores), 0),
            pc,
            [u64::from(temporary), u64::from(count), 0],
            None,
        ),
        Inst::CaptureClose { capture, temporary } => row(
            (codes::CAPTURE_CLOSE, 0, 0),
            pc,
            [u64::from(capture), u64::from(temporary), 0],
            None,
        ),
        Inst::CaptureCloseBack { capture, temporary } => row(
            (codes::CAPTURE_CLOSE_BACK, 0, 0),
            pc,
            [u64::from(capture), u64::from(temporary), 0],
            None,
        ),
        Inst::ResetCaptures { first, count } => row(
            (codes::RESET_CAPTURES, 0, 0),
            pc,
            [u64::from(first), u64::from(count), 0],
            None,
        ),
        Inst::Backreference { .. } | Inst::BackreferenceBack { .. } => {
            backreference_instruction(plan, pc)
        }
        _ => look_or_class_instruction(plan, looks, pc),
    }
}

/// The row of a backreference at `pc` (`capture_instruction`), forward or backward.
fn backreference_instruction(plan: &NativePlan, pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Backreference {
            first,
            count,
            ignore_case,
            unicode,
        } => row(
            (
                codes::BACKREFERENCE,
                u8::from(ignore_case) | u8::from(unicode) << 1,
                0,
            ),
            pc,
            [u64::from(first), u64::from(count), 0],
            None,
        ),
        Inst::BackreferenceBack {
            first,
            count,
            ignore_case,
            unicode,
        } => row(
            (
                codes::BACKREFERENCE,
                u8::from(ignore_case) | u8::from(unicode) << 1,
                1,
            ),
            pc,
            [u64::from(first), u64::from(count), 0],
            None,
        ),
        _ => unreachable!("a backreference instruction"),
    }
}

/// The row of a class or lookahead instruction at `pc` (`capture_instruction`).
fn look_or_class_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::ClassWidths { class, backward } => row(
            (codes::CLASS_WIDTHS, u8::from(backward), 0),
            pc,
            [u64::from(class), 0, 0],
            None,
        ),
        Inst::Look { negative, end } => row(
            (codes::LOOK, u8::from(negative), 0),
            pc,
            [u64::from(end), mark_slot(looks, pc), 0],
            None,
        ),
        Inst::LookSucceed => {
            let (look, negative, end) = look_of(plan, pc);
            row(
                (codes::LOOK_SUCCEED, u8::from(negative), 0),
                pc,
                [u64::from(end), mark_slot(looks, look), 0],
                pc_taken(end),
            )
        }
        _ => unreachable!("every instruction is a unit, a flow or a capture instruction"),
    }
}

/// The resume of kind `kind` (its second code `second`) at `pc`, which continues at `taken`.
fn resume(kind: u8, second: u8, pc: u32, holes: [u64; 3], taken: u32) -> Planned {
    row((codes::RESUME, kind, second), pc, holes, pc_taken(taken))
}

/// The resume of a choice at `pc`: the other way the instruction at `pc` can go.
fn choice_resume(pc: u32) -> (u8, u32, Planned) {
    (
        codes::RESUME_CHOICE,
        pc,
        resume(codes::RESUME_CHOICE, 0, pc, [0; ROW_HOLE_COUNT], pc),
    )
}

/// The resume of a greedy repeat's give-back (`kind`), after the repeat whose successor is
/// `after`.
fn greedy_resume(kind: u8, after: u32) -> (u8, u32, Planned) {
    (
        kind,
        after,
        resume(kind, 0, after, [0; ROW_HOLE_COUNT], after),
    )
}

/// The resume of a lazy repeat's take-more (`kind`) of one unit test, after the repeat whose
/// successor is `after`.
fn lazy_resume(kind: u8, test: UnitTest, after: u32) -> (u8, u32, Planned) {
    let (test_kind, value) = test_code(test);
    (
        kind,
        after,
        resume(kind, test_kind, after, [value, 0, 0], after),
    )
}

/// The resume a repeat pushes after its instruction at `repeat`: its give-back or take-more.
fn repeat_resume(inst: &Inst, repeat: u32) -> Option<(u8, u32, Planned)> {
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
        } => Some(lazy_resume(codes::RESUME_LAZY, test, after)),
        Inst::UnitRepeatBack { greedy: true, .. } => {
            Some(greedy_resume(codes::RESUME_GREEDY_BACK, after))
        }
        Inst::UnitRepeatBack {
            test,
            greedy: false,
            ..
        } => Some(lazy_resume(codes::RESUME_LAZY_BACK, test, after)),
        _ => None,
    }
}

/// The resume a lookahead pushes on its failure, at the lookahead's index `look`.
fn look_fail_resume(inst: &Inst, look: u32) -> Option<(u8, u32, Planned)> {
    match *inst {
        Inst::Look { negative, end } => Some((
            codes::RESUME_LOOK_FAIL,
            look,
            resume(
                codes::RESUME_LOOK_FAIL,
                u8::from(negative),
                look,
                [u64::from(end), 0, 0],
                end,
            ),
        )),
        _ => None,
    }
}

/// The resumes the program's instructions push, each with its row: a choice at every pc (a
/// split's alternative, a dispatch's branch, a loop's other way, a class's shorter match), a
/// repeat's give-back or take-more after it, a lookahead's failure.
fn resumes(plan: &NativePlan) -> Vec<(u8, u32, Planned)> {
    let count = plan.insts.len() as u32;
    let mut rows: Vec<(u8, u32, Planned)> = (0..count).map(choice_resume).collect();
    for (index, inst) in plan.insts.iter().enumerate() {
        let index = index as u32;
        rows.extend(repeat_resume(inst, index));
        rows.extend(look_fail_resume(inst, index));
    }
    rows
}

/// The enter row, which continues at the entry, then each pc's row in order (so a pc's next
/// row is the next pc's).
fn instruction_rows(plan: &NativePlan, looks: &[u32], count: usize) -> Vec<Planned> {
    let enter = row(
        (codes::ENTER, 0, 0),
        0,
        [0; ROW_HOLE_COUNT],
        Some(Target::Pc(plan.entry)),
    );
    let mut planned = vec![enter];
    planned.extend((0..count as u32).map(|pc| instruction(plan, looks, pc)));
    planned
}

/// The backtrack row, which takes the restart, then the restart row, which continues at the
/// entry in `restart_mode`.
fn backtrack_rows(plan: &NativePlan, restart_mode: u8) -> [Planned; 2] {
    [
        row(
            (codes::BACKTRACK, 0, 0),
            0,
            [0; ROW_HOLE_COUNT],
            Some(Target::Restart),
        ),
        row(
            (
                codes::RESTART,
                restart_mode,
                u8::from(plan.restart_skip.is_some()),
            ),
            0,
            [0; ROW_HOLE_COUNT],
            Some(Target::Pc(plan.entry)),
        ),
    ]
}

/// The rows of `plan`, in placement order (`RowPlan`): the enter and instruction rows, the
/// backtrack and restart rows, each resume's row, then the fail and overflow leaves.
pub(super) fn row_plan(
    plan: &NativePlan,
    looks: &[u32],
    restart_mode: u8,
    count: usize,
) -> RowPlan {
    let mut planned = instruction_rows(plan, looks, count);
    let backtrack = planned.len();
    planned.extend(backtrack_rows(plan, restart_mode));
    let restart_row = backtrack + 1;
    let resume_rows = resumes(plan);
    let first_resume = planned.len();
    let ids: Vec<usize> = resume_rows
        .iter()
        .map(|(kind, pc, _)| resume_slot(*kind, *pc, count))
        .collect();
    planned.extend(resume_rows.into_iter().map(|(_, _, row)| row));
    let fail = planned.len();
    planned.push(leaf_row("leave_regexp_fail", 0));
    planned.push(leaf_row("leave_regexp_overflow", 0));
    RowPlan {
        planned,
        backtrack,
        restart_row,
        first_resume,
        ids,
        fail,
        overflow: fail + 1,
    }
}
