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
use crate::places::{DEST, LEFT, Places, RIGHT, finish};
use crate::staged::{
    Comparison, Concrete, Domain, Frame, Int32, NegativeZero, NumberOperation, NumericFrame,
    Operation, Overflow, Step, numeric, op_kind, step_arith_of, step_flow_of, step_generic_of,
    step_of,
};
use crate::typed_ir::Representation;
use crate::vm::operations::{
    I32BitwiseStage, NumberArithmetic, NumberBitwise, NumberRelation, NumberUnary,
    number_bitwise_f64_result,
};
pub(crate) use crate::words::*;

pub(crate) use crate::codes::*;
pub(crate) use crate::places::{deliver, index_of, number_word, read_place, widen};

#[path = "numeric/arith.rs"]
mod arith;
#[path = "numeric/bitwise.rs"]
mod bitwise;
#[path = "numeric/guard.rs"]
mod guard;
#[path = "numeric/math.rs"]
mod math;

/// A row over a pinned double, other than a bitwise row (which reads a double as its ToInt32).
/// Whether one of a row's places is a pinned double, so the row computes in binary64.
pub(crate) const fn any_double(d: u8, a: u8, b: u8) -> bool {
    d >= PINF || a >= PINF || b >= PINF
}

const fn is_double_row<const K: u8, const D: u8, const A: u8, const B: u8>() -> bool {
    any_double(D, A, B) && K <= NE && !is_bitwise(K)
}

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

/// The variant `K` of the `NumberOperation` a row runs (`numeric::kind`), so `staged` instantiates only its arm.
pub(crate) struct Kind<const K: u8>;

/// The staged Number operation over the row's places: its word, `None` where it left.
#[inline(always)]
fn staged<const KIND: u8>(
    frame: &mut Places,
    operation: NumberOperation,
    _: Kind<KIND>,
) -> Option<u64> {
    match numeric::step_of::<KIND, _, _>(&mut Concrete::from_hole(0), frame, operation) {
        Step::Value(word) => Some(word),
        _ => None,
    }
}

/// The staged `CompareJump` of `comparison` over the row's registers LEFT and RIGHT, negated: it branches to the taken
/// successor where the comparison fails. Every jump row runs it, so each test is the staged step's own.
#[inline(always)]
// HAND-WRITTEN [Operation CompareJump]
// Why: builds a CompareJump row from fixed register operands and a negation flag, then runs the staged step over it
// Delete by: decode the jump row from the instruction with Operation decode so its operands come from the row, not constants
fn compare_jump(mut frame: Places, comparison: Comparison) -> Out {
    let operation = Operation::CompareJump {
        comparison,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        negate: true,
    };
    branched(
        step_generic_of::<{ op_kind::COMPARE_JUMP }, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            operation,
        ),
        frame,
    )
}

/// A move or a spill: the first operand into the destination, converted to its representation
// HAND-WRITTEN [Operation Move]
// Why: builds the Move row with fixed destination and source registers before running the staged step
// Delete by: decode the copy row from the instruction with Operation decode so the register pair comes from the row
/// (`Operation::Move`).
#[inline(always)]
// HAND-WRITTEN [Operation Move]
// Why: fixes the copy operands to the DEST and LEFT slots and keeps only whether the step produced a value
// Delete by: a reads/writes query on the staged row (staged/effects.rs) should report the touched places instead
fn copy_row(mut frame: Places) -> Out {
    let copied = step_flow_of::<{ op_kind::MOVE }, _, _>(
        &mut Concrete::from_hole(0),
        &mut frame,
        Operation::Move {
            destination: DEST,
            source: LEFT,
        },
    );
    finish(frame, matches!(copied, Step::Value(_)))
}

/// Whether an interrupt was requested: the staged `gated_poll` row over the process-wide attention
/// byte (hole 3, an absolute word the planner patches with `execution_interrupt::attention_address`)
/// and the run's own byte (the context's pointer at hole 0). The frame's `safepoint` answers it for
// HAND-WRITTEN [Operation Safepoint]
// Why: reads the process-wide attention byte through a hand-patched absolute hole and the run's context pointer
// Delete by: the staged poll row should own this read, with the attention address carried by an edge fact minted at publish
/// the staged `Operation::Safepoint`.
#[inline(always)]
pub(crate) fn interrupted(s: &S) -> bool {
    crate::staged::poll::gated_poll(
        &mut Concrete::from_hole(0),
        hole64::<HOLE_FOURTH>(),
        (s.ctx + hole::<0>()) as u64,
        (),
    )
    .is_none()
}

// HAND-WRITTEN [Operation Safepoint]
// Why: builds a Safepoint row by hand and matches its Value result to decide whether the row may continue
// Delete by: the frame's safepoint query on the staged row should return the continue decision with no row built here
/// The staged `Operation::Safepoint` over the row's places: whether the row may continue.
#[inline(always)]
// HAND-WRITTEN [Operation Safepoint]
// Why: passes a literal unit proof into the Safepoint row, so the poll's proof is hard-coded at the call site
// Delete by: the staged poll row should take its proof from an edge fact minted at publish, not a literal unit value
fn poll_step(frame: &mut Places) -> bool {
    matches!(
        step_of::<{ op_kind::SAFEPOINT }, _, _>(
            &mut Concrete::from_hole(0),
            frame,
            Operation::Safepoint { proof: () }
        ),
        Step::Value(_)
    )
}

// HAND-WRITTEN [Operation BackEdge]
// Why: builds a BackEdge row by hand to poll the interrupt flag and count the taken edge
// Delete by: decode the back-edge row from the instruction so the row carries its own poll and count, not this builder
/// The staged `Operation::BackEdge` over the row's places: polls the interrupt flag, then counts the taken edge.
#[inline(always)]
// HAND-WRITTEN [Operation BackEdge]
// Why: fixes the back-edge proof to unit and tests for a value outcome to decide continuation
// Delete by: a staged fusion row for jump plus back edge should own the poll and count, replacing this wrapper
fn back_edge_step(frame: &mut Places) -> bool {
    matches!(
        step_of::<{ op_kind::BACK_EDGE }, _, _>(
            &mut Concrete::from_hole(0),
            frame,
            Operation::BackEdge { proof: () }
        ),
        Step::Value(_)
    )
}

// HAND-WRITTEN [Operation Jump]
// Why: chooses the Jump row shape to run, polling the interrupt flag before it when the loop is watched
// Delete by: the staged jump row should carry its watch flag as a field so this match on the const flag is not needed
/// A jump (`Operation::Jump`) that polls the interrupt flag first where `WATCHED`, and counts a
// HAND-WRITTEN [Operation BackEdge]
// Why: selects the back-edge count for taken jumps by a const flag at the call site, not by the row
// Delete by: the staged back-edge row should be its own fusion row, selected by decode rather than by this const flag
/// taken edge where `COUNT` (`Operation::BackEdge`).
#[inline(always)]
// HAND-WRITTEN [Operation Jump]
// Why: builds the Jump row with no operands and maps its Control outcome to Taken or Exit by hand
// Delete by: decode the Jump row from the instruction and let branched handle its Control outcome, as truth_row does
fn jump_row<const WATCHED: bool, const COUNT: bool>(mut frame: Places) -> Out {
    let proceed = match (WATCHED, COUNT) {
        (true, true) => back_edge_step(&mut frame),
        (true, false) => poll_step(&mut frame),
        (false, _) => true,
    };
    if !proceed {
        return Out::Exit(frame.s);
    }
    match step_flow_of::<{ op_kind::JUMP }, _, _>(
        &mut Concrete::from_hole(0),
        &mut frame,
        Operation::Jump,
    ) {
        Step::Control(()) => Out::Taken(frame.s),
        _ => Out::Exit(frame.s),
    }
}

// HAND-WRITTEN [Operation Safepoint]
// Why: runs the Safepoint row by hand and turns its continue decision into Next or Exit
// Delete by: a staged row for a plain poll should return the Next or Exit decision itself, so this wrapper can go
/// Polls the interrupt flag (`Operation::Safepoint`) and continues.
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
fn control_row<const K: u8, const D: u8, const A: u8, const B: u8>(frame: Places) -> Out {
    match K {
        JUMP => jump_row::<false, false>(frame),
        JUMP_POLL => jump_row::<true, true>(frame),
        JUMP_WATCH => jump_row::<true, false>(frame),
        _ => poll_row(frame),
    }
}

// HAND-WRITTEN [Operation JumpIf]
// Why: builds a JumpIf row on the first operand and picks the taken successor from a const flag
// Delete by: decode the conditional jump from the instruction with Operation decode instead of constructing it here
/// A conditional jump on the first operand's truthiness (`Operation::JumpIf`): to the taken
/// successor where it is `WHEN`; a value whose heap cell decides it leaves.
#[inline(always)]
// HAND-WRITTEN [Operation JumpIf]
// Why: fixes the JumpIf register and taken flag in code and runs the staged step over them
// Delete by: the staged JumpIf row should carry its register and taken fields, with truthiness an edge fact at publish
fn truth_row<const WHEN: bool>(mut frame: Places) -> Out {
    let jumped = step_flow_of::<{ op_kind::JUMP_IF }, _, _>(
        &mut Concrete::from_hole(0),
        &mut frame,
        Operation::JumpIf {
            register: LEFT,
            taken: WHEN,
        },
    );
    branched(jumped, frame)
}

/// The logical negation of the first operand's truthiness into the destination
// HAND-WRITTEN [Operation LogicalNot]
// Why: builds the LogicalNot row with fixed destination and source registers and runs the arithmetic step
// Delete by: decode the LogicalNot row from the instruction so its registers come from the row, not constants here
/// (`Operation::LogicalNot`).
#[inline(always)]
// HAND-WRITTEN [Operation LogicalNot]
// Why: tests whether the staged step produced a value to decide if the negation landed in the destination
// Delete by: a reads/writes query on the staged row (staged/effects.rs) can report whether the destination was written
fn not_row(mut frame: Places) -> Out {
    let negated = step_arith_of::<{ op_kind::LOGICAL_NOT }, _, _>(
        &mut Concrete::from_hole(0),
        &mut frame,
        Operation::LogicalNot {
            destination: DEST,
            source: LEFT,
        },
    );
    finish(frame, matches!(negated, Step::Value(_)))
}

/// The jumps, the poll and the tests that branch: `control_row`'s jumps, then the bit test and the nullish and
/// boolean identity tests of the arithmetic module.
#[inline(always)]
fn test_run<const K: u8, const D: u8, const A: u8, const B: u8>(frame: Places) -> Out {
    match K {
        JUMP | JUMP_POLL | JUMP_WATCH | POLL => control_row::<K, D, A, B>(frame),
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
fn control_run<const K: u8, const D: u8, const A: u8, const B: u8>(frame: Places) -> Out {
    match K {
        GUARD => guard::guard_row::<D>(frame),
        UNBOX => guard::unbox_row(frame),
        UNBOX_INT => guard::unbox_int_row(frame),
        JUMP_TRUE => truth_row::<true>(frame),
        JUMP_FALSE => truth_row::<false>(frame),
        _ => test_run::<K, D, A, B>(frame),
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

/// One row, by kind and places. `SPEC` rows take int32 operands only.
#[inline(always)]
pub(crate) fn run<const K: u8, const D: u8, const A: u8, const B: u8, const SPEC: bool>(
    s: S,
) -> Out {
    let frame = Places::new::<D, A, B>(s);
    match K {
        MOVE | COPY | SPILL => copy_row(frame),
        _ => arith::value_run::<K, D, A, B, SPEC>(frame),
    }
}
