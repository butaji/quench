//! The Number rows over tagged `Value` words: one stencil per (kind, destination, operands,
//! speculate) combination, compiled by LLVM from the runtime's own rows. Every row that the
//! interpreter decodes to a staged `Operation` runs that operation's step over the stencil's
//! operand places (`places.rs`): arithmetic, relations, bitwise, negation and the Number-valued
//! moves, jumps, truthiness and polls. What this file adds is the dispatch from a row's codes to
//! those operations (which representation a place's proof asks for), and the rows that have no
//! staged operation: the guard that proves a representation and the tag of a fresh int slot.
//!
//! A row computes into `Out`: continue at the next row, branch to the taken successor, or leave
//! through exit 0 with the registers as they were at the row's start (every proof comes before
//! any write to a pinned register).

use crate::bytecode::Operand;
use crate::codes::*;
use crate::places::{DEST, LEFT, Places, RIGHT, finish, number_step, read_place, widen};
use crate::staged::stencil_rows::{
    step_back_edge_of, step_compare_jump_of, step_jump_if_of, step_jump_of, step_logical_not_of,
    step_move_of, step_safepoint_of,
};
use crate::staged::{
    ArithFrame, ArithmeticMode, Comparison, Concrete, Domain, Frame, Int32, NegativeZero,
    NumberOperation, NumberProof, Overflow, Step, TruthRule, numeric, op_kind,
};
use crate::typed_ir::Representation;
use crate::vm::operations::{
    I32BitwiseStage, NumberArithmetic, NumberBitwise, NumberRelation, NumberUnary,
    number_bitwise_f64_result,
};
use crate::words::*;

#[path = "numeric/arith.rs"]
mod arith;
#[path = "numeric/bitwise.rs"]
mod bitwise;
#[path = "numeric/guard.rs"]
mod guard;
#[path = "numeric/math.rs"]
mod math;

/// The outcome of a staged step that decides a branch: the taken successor where the frame took
/// the branch, the next row where it did not, and an exit where the step left.
#[inline(always)]
fn branched(decided: Step<u64, ()>, frame: Places) -> Out {
    match decided {
        Step::Control(()) if frame.taken => Out::Taken(frame.s),
        Step::Control(()) => Out::Next(frame.s),
        _ => Out::Exit(frame.s),
    }
}

/// The staged `CompareJump` of `comparison` over the row's registers LEFT and RIGHT, negated: it branches to the taken
/// successor where the comparison fails. Every jump row runs it, so each test is the staged step's own.
#[inline(always)]
fn compare_jump(mut frame: Places, comparison: Comparison) -> Out {
    branched(
        step_compare_jump_of::<op_kind::kind_types::CompareJump_, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            comparison,
            LEFT,
            RIGHT,
        ),
        frame,
    )
}

/// A move or a spill: the first operand into the destination, converted to its representation.
#[inline(always)]
fn copy_row(mut frame: Places) -> Out {
    let copied = step_move_of::<op_kind::kind_types::Move_, _, _>(
        &mut Concrete::from_hole(0),
        &mut frame,
        DEST,
        LEFT,
    );
    finish(frame, matches!(copied, Step::Value(_)))
}

/// The staged safepoint over the row's places: whether the row may continue.
#[inline(always)]
fn poll_step(frame: &mut Places) -> bool {
    matches!(
        step_safepoint_of::<op_kind::kind_types::Safepoint_, _, _>(&mut Concrete::from_hole(0), frame, ()),
        Step::Value(_)
    )
}

/// The staged back edge over the row's places: polls the interrupt flag, then counts the taken edge.
#[inline(always)]
fn back_edge_step(frame: &mut Places) -> bool {
    matches!(
        step_back_edge_of::<op_kind::kind_types::BackEdge_, _, _>(&mut Concrete::from_hole(0), frame, ()),
        Step::Value(_)
    )
}

/// A jump that polls the interrupt flag first where `WATCHED`, and counts a taken edge where `COUNT`.
#[inline(always)]
fn jump_row<const WATCHED: bool, const COUNT: bool>(mut frame: Places) -> Out {
    let proceed = match (WATCHED, COUNT) {
        (true, true) => back_edge_step(&mut frame),
        (true, false) => poll_step(&mut frame),
        (false, _) => true,
    };
    if !proceed {
        return Out::Exit(frame.s);
    }
    match step_jump_of::<op_kind::kind_types::Jump_, _, _>(&mut Concrete::from_hole(0), &mut frame) {
        Step::Control(()) => Out::Taken(frame.s),
        _ => Out::Exit(frame.s),
    }
}

/// Polls the interrupt flag and continues.
#[inline(always)]
fn poll_row(mut frame: Places) -> Out {
    if poll_step(&mut frame) {
        Out::Next(frame.s)
    } else {
        Out::Exit(frame.s)
    }
}

/// The control rows: a jump (polling the interrupt flag, watching the loop's budget, or neither)
/// and the poll alone.
#[inline(always)]
fn control_row<const K: u8>(frame: Places) -> Out {
    dispatch_static! { K,
        JUMP => jump_row::<false, false>(frame),
        JUMP_POLL => jump_row::<true, true>(frame),
        JUMP_WATCH => jump_row::<true, false>(frame),
        _ => poll_row(frame),
    }
}

/// A conditional jump on the first operand's truthiness: to the taken successor where it is `WHEN`;
/// a value whose heap cell decides it leaves.
#[inline(always)]
fn truth_row<const WHEN: bool>(mut frame: Places, truth: TruthRule) -> Out {
    let jumped = step_jump_if_of::<op_kind::kind_types::JumpIf_, _, _>(
        &mut Concrete::from_hole(0),
        &mut frame,
        LEFT,
        WHEN,
        truth,
    );
    branched(jumped, frame)
}

/// The logical negation of the first operand's truthiness into the destination.
#[inline(always)]
fn not_row(mut frame: Places, truth: TruthRule) -> Out {
    let negated = step_logical_not_of::<op_kind::kind_types::LogicalNot_, _, _>(
        &mut Concrete::from_hole(0),
        &mut frame,
        DEST,
        LEFT,
        truth,
    );
    finish(frame, matches!(negated, Step::Value(_)))
}

/// The jumps, the poll and the tests that branch: `control_row`'s jumps, then the bit test and the nullish and
/// boolean identity tests of the arithmetic module.
#[inline(always)]
fn test_run<const K: u8>(frame: Places) -> Out {
    dispatch_static! { K,
        JUMP | JUMP_POLL | JUMP_WATCH | POLL => control_row::<K>(frame),
        BIT_TEST => arith::bit_test_row(frame),
        NULLISH_EQ => arith::nullish_row::<false>(frame),
        NULLISH_NE => arith::nullish_row::<true>(frame),
        BOOL_TRUE => arith::boolean_row::<true>(frame),
        BOOL_FALSE => arith::boolean_row::<false>(frame),
        _ => tag_init(frame.s),
    }
}

/// The guard, unbox and truth rows, then the jumps and tests of `test_run`.
#[inline(always)]
fn control_run<const K: u8, const D: u8>(frame: Places) -> Out {
    dispatch_static! { K,
        GUARD => guard::guard_row::<D>(frame),
        UNBOX => guard::unbox_row(frame),
        UNBOX_INT => guard::unbox_int_row(frame),
        JUMP_TRUE => truth_row::<true>(frame, TruthRule::Coercive),
        JUMP_FALSE => truth_row::<false>(frame, TruthRule::Coercive),
        JUMP_TRUE_NF => truth_row::<true>(frame, TruthRule::NullishOrFalse),
        JUMP_FALSE_NF => truth_row::<false>(frame, TruthRule::NullishOrFalse),
        _ => test_run::<K>(frame),
    }
}

/// The tag of a fresh int slot: the upper half of its word. No staged operation writes a slot's
/// tag half alone; the stencil's own representation write.
#[inline(always)]
fn tag_init(s: S) -> Out {
    // SAFETY: the frame slot of hole 0 is writable; the stencil writes its tag half only.
    unsafe { (slot::<0>(&s).wrapping_add(HIGH_HALF_AT) as *mut u32).write(INT_HIGH as u32) };
    Out::Next(s)
}

/// Source positions are frame data. The destination selects the guard and
/// unsigned shift fallback. Both are fixed before the operation is inlined.
#[inline(always)]
pub(crate) fn run<const K: u8, const D: u8, const DOUBLE: bool, const SPEC: bool>(
    s: S,
    a: u8,
    b: u8,
) -> Out {
    let frame = Places::at(s, D, a, b);
    dispatch_static! { K,
        MOVE | COPY | SPILL => copy_row(frame),
        ADD..=DIV => arith::arith_row::<K, DOUBLE, SPEC>(frame),
        ADD_NO_OVERFLOW | SUB_NO_OVERFLOW => arith::exact_arith_row::<K>(frame),
        AND..=USHR => bitwise::bitwise_row::<K, D>(frame),
        LT..=NE => arith::compare_row::<K, DOUBLE, SPEC>(frame),
        _ => math::math_run::<K, D, SPEC>(frame),
    }
}
