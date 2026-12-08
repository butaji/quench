//! The arithmetic rows: `+`, `-`, `*` and `/` of two Numbers, with the int32 fast path a tagged frame proves.

use super::super::Float64;
use super::*;

/// The word no int32 fast path yields. An int32 word is its low 32 bits, so a word above them names no
/// int32, and the row takes the binary64 path.
const NOT_INT32: u64 = 1 << u32::BITS;

/// Arithmetic of two operands in `domain`; the result in `domain` or widened to binary64.
#[inline(always)]
pub(super) fn arithmetic<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: ArithmeticOperation,
) -> Step<S::Word, F::Control> {
    match op.domain {
        Domain::Float64 => {
            match number_arithmetic(
                stage,
                frame,
                op.destination,
                (op.left, op.right),
                op.operation,
            ) {
                Some(result) => Step::Value(result),
                None => Step::Unresolved,
            }
        }
        Domain::Int32 => {
            let Some((left, right)) = operands(stage, frame, op.left, op.right, op.domain) else {
                return Step::Unresolved;
            };
            let miss = frame.miss();
            let overflow = (op.overflow, op.zero);
            int_arithmetic_result(
                stage,
                frame,
                op.destination,
                left,
                right,
                op.operation,
                overflow,
                miss,
            )
        }
    }
}

/// `left operation right` of two Number operands, defining `destination` with its Number word. A frame that
/// keeps Numbers tagged takes the int32 fast path where both operands are int32 at run time (`packed_int`).
/// `None` where an operand is no Number, which leaves the row.
#[inline(always)]
pub(super) fn number_arithmetic<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right): (Operand, Operand),
    operation: NumberArithmetic,
) -> Option<S::Word> {
    let Some(fact) = frame.tagged_number_fact().filter(|_| operation.integral()) else {
        return float_into(stage, frame, destination, (left, right), operation);
    };
    let Some((ints, tests)) = fast_int_pair(stage, frame, left, right) else {
        return float_into(stage, frame, destination, (left, right), operation);
    };
    // A pair whose tags are not both int32 settles on its tags alone, with no int32 arithmetic spent first.
    let packed = packed_int(stage, operation, ints, tests);
    let taken = stage.ne_imm(packed, NOT_INT32);
    let boxed_int = frame.int_result(stage, packed);
    let boxed = stage.choose_leaving(
        taken,
        #[inline(always)] |_| Some(boxed_int),
        #[inline(always)]
        |stage| {
            let number = float_operation(stage, frame, (left, right), operation)?;
            frame.note_beyond_int32(stage, left, right);
            Some(stage.box_number(Float64::of_row(number)))
        },
    )?;
    frame.write(stage, destination, boxed, fact);
    Some(boxed)
}

/// The int32 words of both operands with their tag tests (`fast_int`), `None` where either has no int32 word.
#[inline]
fn fast_int_pair<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    left: Operand,
    right: Operand,
) -> Option<((S::Word, S::Word), [Option<S::Cond>; 2])> {
    let (Some((left_int, left_test)), Some((right_int, right_test))) =
        (fast_int(stage, frame, left), fast_int(stage, frame, right))
    else {
        return None;
    };
    Some(((left_int, right_int), [left_test, right_test]))
}

/// The binary64 result of `operation` over the two Numbers, defining `destination` with it (`number_fact`).
#[inline(always)]
fn float_into<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right): (Operand, Operand),
    operation: NumberArithmetic,
) -> Option<S::Word> {
    let result = float_operation(stage, frame, (left, right), operation)?;
    frame.note_beyond_int32(stage, left, right);
    let fact = frame.number_fact();
    frame.write(stage, destination, result, fact);
    Some(result)
}

/// The packed int32 result of an integral `operation` over two int32 words: the int32 result where both tags
/// (`tests`) are int32, else `NOT_INT32`.
#[inline(always)]
fn packed_int<S: NumericStage>(
    stage: &mut S,
    operation: NumberArithmetic,
    (left, right): (S::Word, S::Word),
    tests: [Option<S::Cond>; 2],
) -> S::Word {
    match both_tests(stage, tests) {
        Some(tests) => stage.choose(
            tests,
            #[inline(always)]
            |stage| int_fast_result(stage, operation, left, right),
            #[inline(always)]
            |stage| stage.constant(NOT_INT32),
        ),
        None => int_fast_result(stage, operation, left, right),
    }
}

/// `left operation right` of two int32 words, as the int32 result where it neither overflows nor is `-0`
/// (`negative_zero`); `NOT_INT32` otherwise. Only integral operations (add, subtract, multiply) reach it.
#[inline(always)]
fn int_fast_result<S: NumericStage>(
    stage: &mut S,
    operation: NumberArithmetic,
    left: S::Word,
    right: S::Word,
) -> S::Word {
    let (result, overflowed) = stage.int_arithmetic(operation, left, right);
    let mut fast = stage.not(overflowed);
    if let Some(zero) = negative_zero(stage, operation, left, right, result) {
        let not_zero = stage.not(zero);
        fast = stage.both(fast, not_zero);
    }
    let sentinel = stage.constant(NOT_INT32);
    stage.select(fast, result, sentinel)
}

/// `left operation right` of two Number operands as binary64 (`float_word`); `None` where an operand is no Number.
#[inline(always)]
fn float_operation<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (left, right): (Operand, Operand),
    operation: NumberArithmetic,
) -> Option<S::Word> {
    let (left, right) = operands(stage, frame, left, right, Domain::Float64)?;
    Some(stage.float_arithmetic(operation, left, right))
}
