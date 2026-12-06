//! The regexp rows: each instruction shape's stencil is `quench_regexp`'s own row
//! (`backtrack::machine`) run on `Stencil` (`regexp_stage.rs`), the b-jit's projection of the
//! regexp `Machine`: positions and flags are machine words, the static operands are holes, and a
//! step's way on is the row's successor. The interpreter (`Concrete`) and the u-jit
//! (`staged::regexp`'s `Emit`) run the same rows, so the three tiers cannot disagree on what an
//! instruction means. The search driver's routines (`backtrack`, `restart`, `enter`) are the
//! stage's.
#![allow(dead_code)]

use crate::regexp_layout::*;
use crate::words::{HIGH_SHIFT, S, hole64};

use super::regexp_stage::machine::{self as m, Cursor, Machine, Resumed, Step};
use super::regexp_stage::matcher::AssertionTest;
use super::regexp_stage::{Stencil, UnitTest, Way, assertion, backtrack, enter, restart, test};
/// A row's second flag bit in its code operand (the first is `1`).
const FLAG_TWO: u8 = 2;
/// The pc a step does not take or continue to: no row's pc equals it, so nothing is patched.
const NO_PC: u32 = u32::MAX;

/// The row of codes `K`, `A`, `B` (`regexp_layout.rs`): hole 1 its pc, holes 2 to 4 its
/// instruction's operands; its way on (`Stencil::finish`) the next pc, or the pc the kind takes.
#[inline(always)]
pub(crate) unsafe fn run<const K: u8, const A: u8, const B: u8>(s: S) -> Way {
    let mut stage = unsafe { Stencil::of(s) };
    let pc = hole64::<HOLE_PC>() as u32;
    let (first, second, third) = (
        hole64::<HOLE_FIRST>(),
        hole64::<HOLE_SECOND>(),
        hole64::<HOLE_THIRD>(),
    );
    let at = Cursor::at(pc, stage.s.p[0]);
    let (step, taken) = match K {
        JUMP => return Way::Taken(stage.s),
        UNIT | UNIT_BACK | UNIT_REPEAT | UNIT_REPEAT_BACK => {
            unit_step::<K, A, B>(&mut stage, at, second, third)
        }
        ASSERT | BACKREFERENCE | CLASS_WIDTHS => {
            subject_step::<K, A, B>(&mut stage, at, first, second)
        }
        SPLIT | GUARDED_SPLIT | DISPATCH => choice_step::<K>(&mut stage, at, first, second),
        CAPTURE_OPEN | CAPTURE_CLOSE | CAPTURE_CLOSE_BACK | RESET_CAPTURES => {
            capture_step::<K, A>(&mut stage, at, first, second)
        }
        LOOP_INIT | LOOP_HEAD | LOOP_ITERATE | EMPTY_CHECK | LOOP_TAIL => {
            loop_step::<K, A>(&mut stage, at, first, second, third)
        }
        LOOK | LOOK_SUCCEED => look_step::<K, A>(&mut stage, at, first, second),
        _ => (Step::Fail, NO_PC),
    };
    stage.finish(step, pc + 1, taken)
}

/// The unit rows: one unit matched by the test in hole 2, or a counted run of units (holes 3
/// and 4 the minimum and the maximum or the follower).
#[inline(always)]
fn unit_step<const K: u8, const A: u8, const B: u8>(
    stage: &mut Stencil,
    at: Cursor,
    second: u64,
    third: u64,
) -> (Step<usize>, u32) {
    match K {
        UNIT => (m::unit(stage, test::<A, HOLE_FIRST>(), at), NO_PC),
        UNIT_BACK => (m::unit_back(stage, test::<A, HOLE_FIRST>(), at), NO_PC),
        UNIT_REPEAT => (
            m::unit_repeat(
                stage,
                (test::<A, HOLE_FIRST>(), second as u32, third as u32),
                (B & 1 != 0, B & FLAG_TWO != 0),
                at,
            ),
            NO_PC,
        ),
        UNIT_REPEAT_BACK => (
            m::unit_repeat_back(
                stage,
                (test::<A, HOLE_FIRST>(), second as u32, third as u32, B != 0),
                at,
            ),
            NO_PC,
        ),
        _ => (Step::Fail, NO_PC),
    }
}

/// The rows that test the subject at the cursor: an assertion, a back-reference, a class's
/// widths.
#[inline(always)]
fn subject_step<const K: u8, const A: u8, const B: u8>(
    stage: &mut Stencil,
    at: Cursor,
    first: u64,
    second: u64,
) -> (Step<usize>, u32) {
    match K {
        ASSERT => {
            let test = AssertionTest {
                assertion: const { assertion(A) },
                multiline: B & 1 != 0,
                word_ignore_case: B & FLAG_TWO != 0,
            };
            (m::assertion(stage, test, at), NO_PC)
        }
        BACKREFERENCE => (
            m::backreference(
                stage,
                (first as u32, second as u32),
                (A & 1 != 0, A & FLAG_TWO != 0, B != 0),
                at,
            ),
            NO_PC,
        ),
        CLASS_WIDTHS => (m::class_widths(stage, (first as u32, A != 0), at), NO_PC),
        _ => (Step::Fail, NO_PC),
    }
}

/// The rows that branch: a split, a guarded split (hole 3 its guard, taken at hole 2), a
/// dispatch.
#[inline(always)]
fn choice_step<const K: u8>(
    stage: &mut Stencil,
    at: Cursor,
    first: u64,
    second: u64,
) -> (Step<usize>, u32) {
    match K {
        SPLIT => (m::split(stage, first as u32, at), NO_PC),
        GUARDED_SPLIT => {
            let guard = stage.guard(second as u32);
            (
                m::guarded_split(stage, first as u32, guard, at),
                first as u32,
            )
        }
        DISPATCH => (m::dispatch(stage, first as u32, at), NO_PC),
        _ => (Step::Fail, NO_PC),
    }
}

/// The rows that set and close capture slots: the open and close of a group, and the reset of
/// the captures a repeat's body owns.
#[inline(always)]
fn capture_step<const K: u8, const A: u8>(
    stage: &mut Stencil,
    at: Cursor,
    first: u64,
    second: u64,
) -> (Step<usize>, u32) {
    match K {
        CAPTURE_OPEN => (
            m::capture_open(stage, (first as u32, second as u32, A != 0), at),
            NO_PC,
        ),
        CAPTURE_CLOSE => (
            m::capture_close(stage, (first as u32, second as u32), at),
            NO_PC,
        ),
        CAPTURE_CLOSE_BACK => (
            m::capture_close_back(stage, (first as u32, second as u32), at),
            NO_PC,
        ),
        RESET_CAPTURES => (
            m::reset_captures(stage, (first as u32, second as u32), at),
            NO_PC,
        ),
        _ => (Step::Fail, NO_PC),
    }
}

/// The rows of a counted loop: its init, head (hole 2 the counter, hole 3 the minimum (high
/// half) and maximum, hole 4 the exit), iterate, empty check, and tail (hole 2 the counter
/// (high half) and start, hole 3 the minimum, hole 4 the head).
#[inline(always)]
fn loop_step<const K: u8, const A: u8>(
    stage: &mut Stencil,
    at: Cursor,
    first: u64,
    second: u64,
    third: u64,
) -> (Step<usize>, u32) {
    match K {
        LOOP_INIT => (m::loop_init(stage, first as u32, at), NO_PC),
        LOOP_HEAD => (
            m::loop_head(
                stage,
                (first as u32, (second >> HIGH_SHIFT) as u32, second as u32),
                (A != 0, third as u32),
                at,
            ),
            third as u32,
        ),
        LOOP_ITERATE => (m::loop_iterate(stage, first as u32, at), NO_PC),
        EMPTY_CHECK => (m::empty_check(stage, first as u32, at), NO_PC),
        LOOP_TAIL => (
            m::loop_tail(
                stage,
                (
                    (first >> HIGH_SHIFT) as u32,
                    first as u32,
                    second as u32,
                    third as u32,
                ),
                at,
            ),
            third as u32,
        ),
        _ => (Step::Fail, NO_PC),
    }
}

/// The rows of a lookaround: its mark (hole 2 the end, hole 3 the mark's slot) is set before
/// the body runs.
#[inline(always)]
fn look_step<const K: u8, const A: u8>(
    stage: &mut Stencil,
    at: Cursor,
    first: u64,
    second: u64,
) -> (Step<usize>, u32) {
    stage.look = (second as usize, A != 0, first as u32);
    match K {
        LOOK => (stage.lookaround((A != 0, first as u32), at), NO_PC),
        LOOK_SUCCEED => (stage.look_succeed(at), first as u32),
        _ => (Step::Fail, NO_PC),
    }
}

/// The resume of kind `A` (its test's kind `B`) at hole 1's pc, from the frame the backtrack
/// row popped (at the stack's top): the shared row (`machine::resume`) goes on taken at the pc
/// (a negative lookahead's failure at its end, hole 2), or at the one after it by its row's
/// address (a greedy repeat whose follower took its unit).
#[inline(always)]
pub(crate) unsafe fn resume<const A: u8, const B: u8>(s: S) -> Way {
    let mut stage = unsafe { Stencil::of(s) };
    let pc = hole64::<HOLE_PC>() as u32;
    let [_, first, second] = Stencil::frame(stage.s.p[1]);
    match resumed::<A, B>(pc, first, second) {
        Some(entry) => {
            let step = m::resume(&mut stage, entry);
            stage.finish(step, NO_PC, pc)
        }
        None => lookahead_mark::<B>(stage, first),
    }
}

/// The entry of a resume of kind `A` at `pc`; `None` for the lookahead's mark, which is no
/// resume the machine runs.
#[inline(always)]
fn resumed<const A: u8, const B: u8>(
    pc: u32,
    first: usize,
    second: usize,
) -> Option<Resumed<usize, UnitTest>> {
    match A {
        RESUME_CHOICE => Some(Resumed::Choice {
            pc,
            position: second,
        }),
        RESUME_GREEDY => Some(Resumed::Greedy {
            pc,
            floor: first,
            position: second,
        }),
        RESUME_LAZY => Some(Resumed::Lazy {
            pc,
            test: test::<B, HOLE_FIRST>(),
            ceiling: first,
            position: second,
        }),
        RESUME_GREEDY_BACK => Some(Resumed::GreedyBack {
            pc,
            ceiling: first,
            position: second,
        }),
        RESUME_LAZY_BACK => Some(Resumed::LazyBack {
            pc,
            test: test::<B, HOLE_FIRST>(),
            floor: first,
            position: second,
        }),
        _ => None,
    }
}

/// A lookahead's mark: the body found no match. Hole 2 the lookahead's end.
#[inline(always)]
fn lookahead_mark<const B: u8>(mut stage: Stencil, first: usize) -> Way {
    if B == 0 {
        return Way::Fail(stage.s);
    }
    stage.s.p[0] = first;
    Way::Taken(stage.s)
}

/// The row of codes `K`, `A`, `B`, whatever its kind.
#[inline(always)]
pub(crate) unsafe fn row<const K: u8, const A: u8, const B: u8>(s: S) -> Way {
    unsafe {
        match K {
            RESUME => resume::<A, B>(s),
            BACKTRACK => backtrack(s),
            RESTART => restart::<A, B>(s),
            ENTER => enter(s),
            _ => run::<K, A, B>(s),
        }
    }
}
