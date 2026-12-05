//! The stencil rows of a stitched search's instructions: each row's name, codes, operand holes
//! and taken successor, plus the entry, backtrack, restart and leaf rows that run around them.

use super::*;
use crate::compiled::wasm_stitch::HIGH_HALF_SHIFT;
use quench_bjit::regexp::RegexpCode;
use quench_regexp::backtrack::matcher::{Admission, AssertionTest};
use quench_regexp::backtrack::{Assertion, UnitTest};

/// One placed row: a library row by its codes or a routine, its operand holes (2 to 4) and the
/// pc its taken successor is.
pub(super) struct Planned {
    pub(super) name: String,
    pub(super) holes: [u64; 3],
    pub(super) pc: u32,
    pub(super) taken: Option<Target>,
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Pc(u32),
    Restart,
}

pub(super) fn test_word(test: UnitTest) -> u64 {
    match test {
        UnitTest::Exact(unit) => u64::from(unit),
        UnitTest::Set(set) => codes::TEST_SET | u64::from(set),
    }
}

/// A test's kind and its hole.
pub(super) fn test_code(test: UnitTest) -> (u8, u64) {
    match test {
        UnitTest::Exact(unit) => (codes::EXACT, u64::from(unit)),
        UnitTest::Set(set) => (codes::SET, u64::from(set)),
    }
}

pub(super) fn admission_words(admission: Admission<UnitTest>) -> [u64; 3] {
    [
        u64::from(admission.at_start),
        u64::from(admission.at_end),
        test_word(admission.units),
    ]
}

fn assertion_code(assertion: Assertion) -> u8 {
    match assertion {
        Assertion::Start => 0,
        Assertion::End => 1,
        Assertion::StartBuffer => START_BUFFER_CODE,
        Assertion::EndBuffer => END_BUFFER_CODE,
        Assertion::EndBufferOptionalNewline => END_BUFFER_OPTIONAL_NEWLINE_CODE,
        Assertion::Boundary => BOUNDARY_CODE,
        Assertion::NonBoundary => NON_BOUNDARY_CODE,
    }
}

pub(super) fn row(
    (kind, first, second): RegexpCode,
    pc: u32,
    holes: [u64; 3],
    taken: Option<Target>,
) -> Planned {
    Planned {
        name: codes::regexp_name((kind, first, second)),
        holes,
        pc,
        taken,
    }
}

/// A row with one operand hole and no taken successor.
fn hole_row(code: RegexpCode, pc: u32, hole: u64) -> Planned {
    row(code, pc, [hole, 0, 0], None)
}

/// A row without operands, placed as the leaf routine `name`.
pub(super) fn leaf(name: &str) -> Planned {
    Planned {
        name: name.to_string(),
        holes: [0; ROW_HOLE_COUNT],
        pc: 0,
        taken: None,
    }
}

/// The row that enters the search at the program's entry pc.
pub(super) fn enter_row(plan: &NativePlan) -> Planned {
    row(
        (codes::ENTER, 0, 0),
        0,
        [0; ROW_HOLE_COUNT],
        Some(Target::Pc(plan.entry)),
    )
}

/// The row that backtracks into the search's most recent choice.
pub(super) fn backtrack_row() -> Planned {
    row(
        (codes::BACKTRACK, 0, 0),
        0,
        [0; ROW_HOLE_COUNT],
        Some(Target::Restart),
    )
}

/// The row that restarts the search at the entry, in `restart_mode`.
pub(super) fn restart_entry_row(plan: &NativePlan, restart_mode: u8) -> Planned {
    row(
        (
            codes::RESTART,
            restart_mode,
            u8::from(plan.restart_skip.is_some()),
        ),
        0,
        [0; ROW_HOLE_COUNT],
        Some(Target::Pc(plan.entry)),
    )
}

fn taken(target: u32) -> Option<Target> {
    Some(Target::Pc(target))
}

/// The row of the instruction at `pc`: its shape's codes and operands, and the pc it takes.
pub(super) fn instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Unit(test) => test_row(codes::UNIT, 0, pc, test, [0, 0]),
        Inst::UnitBack(test) => test_row(codes::UNIT_BACK, 0, pc, test, [0, 0]),
        Inst::UnitRepeat {
            test,
            min,
            max,
            greedy,
            atomic,
        } => test_row(
            codes::UNIT_REPEAT,
            repeat_shape(greedy, atomic),
            pc,
            test,
            [u64::from(min), u64::from(max)],
        ),
        Inst::UnitRepeatBack {
            test,
            min,
            max,
            greedy,
        } => test_row(
            codes::UNIT_REPEAT_BACK,
            u8::from(greedy),
            pc,
            test,
            [u64::from(min), u64::from(max)],
        ),
        Inst::Assert(test) => assert_row(pc, test),
        Inst::Match => Planned {
            pc,
            ..leaf("leave_regexp_match")
        },
        _ => flow_instruction(plan, looks, pc),
    }
}

/// A unit test's row under `code` and `shape`: the test's kind and value lead its holes, and
/// `bounds` follow.
fn test_row(code: u8, shape: u8, pc: u32, test: UnitTest, bounds: [u64; 2]) -> Planned {
    let (kind, value) = test_code(test);
    row((code, kind, shape), pc, [value, bounds[0], bounds[1]], None)
}

/// The shape of a unit repeat: lazy, greedy, or atomic.
fn repeat_shape(greedy: bool, atomic: bool) -> u8 {
    if !greedy {
        0
    } else if atomic {
        ATOMIC_REPEAT_SHAPE
    } else {
        1
    }
}

fn assert_row(pc: u32, test: AssertionTest) -> Planned {
    row(
        (
            codes::ASSERT,
            assertion_code(test.assertion),
            u8::from(test.multiline) | u8::from(test.word_ignore_case) << 1,
        ),
        pc,
        [0; ROW_HOLE_COUNT],
        None,
    )
}

/// The row of a branch, jump or loop-entry instruction at `pc` (`instruction`).
fn flow_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Split { alternative } => hole_row((codes::SPLIT, 0, 0), pc, u64::from(alternative)),
        Inst::GuardedSplit { alternative, guard } => row(
            (codes::GUARDED_SPLIT, 0, 0),
            pc,
            [u64::from(alternative), u64::from(guard), 0],
            taken(alternative),
        ),
        Inst::Dispatch { table } => hole_row((codes::DISPATCH, 0, 0), pc, u64::from(table)),
        Inst::Jump(target) => row((codes::JUMP, 0, 0), pc, [0; ROW_HOLE_COUNT], taken(target)),
        Inst::LoopInit { counter } => hole_row((codes::LOOP_INIT, 0, 0), pc, u64::from(counter)),
        _ => loop_instruction(plan, looks, pc),
    }
}

/// The row of a loop instruction at `pc` (`flow_instruction`).
fn loop_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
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
            taken(exit),
        ),
        Inst::LoopIterate { start } => hole_row((codes::LOOP_ITERATE, 0, 0), pc, u64::from(start)),
        Inst::EmptyCheck { start } => hole_row((codes::EMPTY_CHECK, 0, 0), pc, u64::from(start)),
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
            taken(head),
        ),
        _ => capture_instruction(plan, looks, pc),
    }
}

/// The row of a capture instruction at `pc` (`loop_instruction`).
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
        _ => backreference_instruction(plan, looks, pc),
    }
}

/// The row of a backreference at `pc`, forward (`back` 0) or backward (1): its case and Unicode
/// flags, and the captures it repeats.
fn backreference_row(
    back: u8,
    pc: u32,
    first: u32,
    count: u32,
    ignore_case: bool,
    unicode: bool,
) -> Planned {
    row(
        (
            codes::BACKREFERENCE,
            u8::from(ignore_case) | u8::from(unicode) << 1,
            back,
        ),
        pc,
        [u64::from(first), u64::from(count), 0],
        None,
    )
}

/// The row of a backreference or class instruction at `pc` (`capture_instruction`).
fn backreference_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Backreference {
            first,
            count,
            ignore_case,
            unicode,
        } => backreference_row(0, pc, first, count, ignore_case, unicode),
        Inst::BackreferenceBack {
            first,
            count,
            ignore_case,
            unicode,
        } => backreference_row(1, pc, first, count, ignore_case, unicode),
        Inst::ClassWidths { class, backward } => hole_row(
            (codes::CLASS_WIDTHS, u8::from(backward), 0),
            pc,
            u64::from(class),
        ),
        _ => look_instruction(plan, looks, pc),
    }
}

/// The row of a lookahead instruction at `pc` (`backreference_instruction`).
fn look_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    let slot = |look: u32| {
        looks
            .iter()
            .position(|known| *known == look)
            .expect("a listed lookahead") as u64
            * MARK_BYTES as u64
    };
    match plan.insts[pc as usize] {
        Inst::Look { negative, end } => row(
            (codes::LOOK, u8::from(negative), 0),
            pc,
            [u64::from(end), slot(pc), 0],
            None,
        ),
        Inst::LookSucceed => {
            let (look, negative, end) = look_of(plan, pc);
            row(
                (codes::LOOK_SUCCEED, u8::from(negative), 0),
                pc,
                [u64::from(end), slot(look), 0],
                taken(end),
            )
        }
        _ => unreachable!("every instruction is a unit, a flow or a capture instruction"),
    }
}

/// The lookahead whose body ends at the `LookSucceed` at `pc`: its pc, negativity and end.
fn look_of(plan: &NativePlan, pc: u32) -> (u32, bool, u32) {
    plan.insts
        .iter()
        .enumerate()
        .find_map(|(look, inst)| match inst {
            Inst::Look { negative, end } if *end == pc + 1 => Some((look as u32, *negative, *end)),
            _ => None,
        })
        .expect("a LookSucceed ends a lookahead's body")
}
