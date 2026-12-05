//! The int32 arithmetic result: a `+`, `-` or `*` of two int32 words defines its result as an int32, leaves, or
//! widens to binary64, as its overflow and negative-zero policy says.

use super::*;

/// `left operation right` of two int32 words under `overflow` and `zero`: the int32 result defines `destination`,
/// a widened overflow defines the binary64 result (`widened_result`), and any other leaves at `miss`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn int_arithmetic_result<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    left_value: S::Word,
    right_value: S::Word,
    operation: NumberArithmetic,
    (overflow, zero): (Overflow, NegativeZero),
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    if matches!(overflow, Overflow::Wrap | Overflow::Impossible) {
        // No overflow is read: the wrapped result alone (`int_wrapping`), then the zero test.
        let result = stage.int_wrapping(operation, left_value, right_value);
        return int_result_unless_negative_zero(
            stage,
            frame,
            destination,
            (left_value, right_value, result),
            operation,
            zero,
            miss,
        );
    }
    let (result, overflowed) = stage.int_arithmetic(operation, left_value, right_value);
    if overflow == Overflow::Exit && stage.guard_false(overflowed, miss).is_none() {
        return Step::Unresolved;
    }
    if overflow == Overflow::Widen {
        let negative_zero = negative_zero(stage, operation, left_value, right_value, result);
        return widened_result(
            stage,
            frame,
            destination,
            (left_value, right_value, result),
            operation,
            overflowed,
            negative_zero,
        );
    }
    int_result_unless_negative_zero(
        stage,
        frame,
        destination,
        (left_value, right_value, result),
        operation,
        zero,
        miss,
    )
}

/// The widening int32 `result` of `operation` over `(left_value, right_value)`: the binary64 result where
/// `overflowed` (or a `negative_zero`) widens it, else the int32 one.
#[inline(always)]
fn widened_result<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left_value, right_value, result): (S::Word, S::Word, S::Word),
    operation: NumberArithmetic,
    overflowed: S::Cond,
    negative_zero: Option<S::Cond>,
) -> Step<S::Word, F::Control> {
    let widen = match negative_zero {
        Some(negative_zero) => stage.either(overflowed, negative_zero),
        None => overflowed,
    };
    // A stage that knows whether the result widens (the interpreter's) writes the int32 or the binary64 it is,
    // rather than the binary64 of either.
    if let Some(widens) = stage.known(widen) {
        return known_widened(
            stage,
            frame,
            destination,
            (left_value, right_value, result),
            operation,
            widens,
        );
    }
    let number = stage.choose(
        widen,
        #[inline(always)]
        |stage| {
            let left = stage.i32_to_f64(left_value);
            let right = stage.i32_to_f64(right_value);
            stage.float_arithmetic(operation, left, right)
        },
        #[inline(always)]
        |stage| stage.i32_to_f64(result),
    );
    define_number(stage, frame, destination, number)
}

/// The widened result of a stage that knows whether the result widens: the binary64 of the operands where it does,
/// else the int32 `result`.
#[inline(always)]
fn known_widened<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left_value, right_value, result): (S::Word, S::Word, S::Word),
    operation: NumberArithmetic,
    widens: bool,
) -> Step<S::Word, F::Control> {
    if !widens {
        return define_int(stage, frame, destination, result);
    }
    let left = stage.i32_to_f64(left_value);
    let right = stage.i32_to_f64(right_value);
    let number = stage.float_arithmetic(operation, left, right);
    define_number(stage, frame, destination, number)
}

/// Defines `destination` with the int32 `result` of `operation`, leaving to `miss` where it is a `-0` product
/// and `zero` asks for the exit.
#[inline(always)]
fn int_result_unless_negative_zero<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right, result): (S::Word, S::Word, S::Word),
    operation: NumberArithmetic,
    zero: NegativeZero,
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    if zero == NegativeZero::Exit
        && let Some(negative_zero) = negative_zero(stage, operation, left, right, result)
        && stage.guard_false(negative_zero, miss).is_none()
    {
        return Step::Unresolved;
    }
    define_int(stage, frame, destination, result)
}

/// `-0` a zero int32 product yields, which no int32 holds: a zero result with a negative
/// sign on either factor.
#[inline(always)]
pub(super) fn negative_zero<S: NumericStage>(
    stage: &mut S,
    operation: NumberArithmetic,
    left: S::Word,
    right: S::Word,
    result: S::Word,
) -> Option<S::Cond> {
    (operation == NumberArithmetic::Multiply).then(|| {
        let zero = stage.i32_is_zero(result);
        let signs = stage.or(left, right);
        let negative = stage.i32_is_negative(signs);
        stage.both(zero, negative)
    })
}
