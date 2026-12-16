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
use crate::typed_ir::Rep;
use crate::vm::operations::{
    I32BitwiseStage, NumberArithmetic, NumberBitwise, NumberRelation, NumberUnary,
    number_bitwise_f64_result,
};
use crate::words::*;

#[macro_use]
#[path = "numeric_modules.rs"]
mod numeric_modules;

/// The outcome of a staged step that decides a branch: the taken successor where the frame took
/// the branch, the next row where it did not, and an exit where the step left.
#[inline(always)]
fn branched<V: crate::places::View>(decided: Step<u64, ()>, frame: Places<V>) -> Out {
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

/// Polls the interrupt flag, counting the edge where `COUNT`, and continues.
#[inline(always)]
fn poll_row<const COUNT: bool>(mut frame: Places) -> Out {
    let proceed = if COUNT { back_edge_step(&mut frame) } else { poll_step(&mut frame) };
    if proceed {
        Out::Next(frame.s)
    } else {
        Out::Exit(frame.s)
    }
}

/// `CountedLoopStep` of the window from the frame slot at hole `HOLE_A` (`places::Window`), its visible register the
/// destination: the staged step's integer arm (`counted_loop::integer_advance`), taken back to the loop's head while
/// the count runs, on past the loop at its end; a window that counts no integers leaves, and the interpreter steps.
#[inline(always)]
fn counted_row(frame: Places) -> Out {
    let window = crate::places::Window { first: slot::<HOLE_A>(&frame.s) };
    let mut frame = frame.with_view(window);
    let step = crate::staged::counted_loop::integer_advance(&mut Concrete::from_hole(0), &mut frame, DEST, crate::places::WINDOW);
    branched(step, frame)
}

/// The control rows: a jump (polling the interrupt flag, watching the loop's budget, or neither)
/// and the poll alone.
#[inline(always)]
fn control_row<const K: u8>(frame: Places) -> Out {
    dispatch_static! { K,
        JUMP => jump_row::<false, false>(frame),
        JUMP_POLL => jump_row::<true, true>(frame),
        JUMP_WATCH => jump_row::<true, false>(frame),
        POLL_COUNT => poll_row::<true>(frame),
        _ => poll_row::<false>(frame),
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

/// The tag of a fresh int slot: the upper half of its word. No staged operation writes a slot's
/// tag half alone; the stencil's own representation write.
#[inline(always)]
fn tag_init(s: S) -> Out {
    // SAFETY: the frame slot of hole 0 is writable; the stencil writes its tag half only.
    unsafe { (slot::<0>(&s).wrapping_add(HIGH_HALF_AT) as *mut u32).write(INT_HIGH as u32) };
    Out::Next(s)
}

/// The arithmetic mode of kind `K` (`is_exact`).
pub(crate) const fn mode_of(kind: u8) -> ArithmeticMode {
    if is_exact(kind) { ArithmeticMode::Exact } else { ArithmeticMode::Canonical }
}

macro_rules! dispatch {
    ($($module:ident $label:literal $path:literal { $($kind:pat => $run:expr,)+ })+) => {
        $(
            #[cfg(stencil_family = $label)]
            #[path = $path]
            mod $module;
        )+

        #[inline(always)]
        pub(crate) fn run<const K: u8, const D: u8, const DOUBLE: bool, const SPEC: bool>(
            s: S, a: u8, b: u8,
        ) -> Out {
            let frame = Places::at(s, D, a, b);
            dispatch_static! { K,
                $($(#[cfg(stencil_family = $label)] $kind => $run(frame),)+)+
                MOVE | COPY | SPILL => copy_row(frame),
                JUMP | JUMP_POLL | JUMP_WATCH | POLL | POLL_COUNT => control_row::<K>(frame),
                COUNTED_STEP => counted_row(frame),
                JUMP_TRUE => truth_row::<true>(frame, TruthRule::Coercive),
                JUMP_FALSE => truth_row::<false>(frame, TruthRule::Coercive),
                JUMP_TRUE_NF => truth_row::<true>(frame, TruthRule::NullishOrFalse),
                JUMP_FALSE_NF => truth_row::<false>(frame, TruthRule::NullishOrFalse),
                TAG_INIT => tag_init(frame.s),
                _ => unreachable!(),
            }
        }
    };
}
numeric_modules!(dispatch);
