//! The remainder rows: `%` of two Numbers, with the int32 remainder where it is an int32 and the binary64 one
//! otherwise.

use super::*;

/// `left % right` in `domain`: an int32 remainder leaves at a zero divisor (NaN) and at a zero with a negative
/// dividend (`-0`, `i32::MIN % -1` included).
#[inline(always)]
pub(super) fn remainder<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: RemainderOperation,
) -> Step<S::Word, F::Control> {
    if op.mode == ArithmeticMode::Exact {
        return exact_remainder(stage, frame, op);
    }
    let Some((left, right)) = operands(stage, frame, op.left, op.right, op.domain) else {
        return Step::Unresolved;
    };
    match op.domain {
        Domain::Float64 => binary64_remainder(stage, frame, op.destination, (left, right)),
        Domain::Int32 => int32_remainder(
            stage,
            frame,
            op.destination,
            (left, right),
            (op.zero, op.divisor_nonzero),
        ),
    }
}

#[inline(always)]
fn exact_remainder<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: RemainderOperation,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let (left, right) = match op.domain {
        Domain::Int32 => {
            let Some(pair) = operands(stage, frame, op.left, op.right, Domain::Int32) else {
                return Step::Unresolved;
            };
            pair
        }
        Domain::Float64 => {
            let (Some((left_int, left_test)), Some((right_int, right_test))) =
                (fast_int(stage, frame, op.left), fast_int(stage, frame, op.right))
            else {
                return Step::Unresolved;
            };
            for test in [left_test, right_test].into_iter().flatten() {
                if stage.guard(test, miss).is_none() {
                    return Step::Unresolved;
                }
            }
            (left_int, right_int)
        }
    };
    exact_int32_remainder(stage, frame, op.destination, left, right)
}

#[inline(always)]
fn exact_int32_remainder<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    left: S::Word,
    right: S::Word,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let left_neg = stage.i32_is_negative(left);
    let left_nonneg = stage.not(left_neg);
    let right_zero = stage.i32_is_zero(right);
    let right_nonzero = stage.not(right_zero);
    let right_neg = stage.i32_is_negative(right);
    let right_nonneg = stage.not(right_neg);
    let right_pos = stage.both(right_nonzero, right_nonneg);
    let fast = stage.both(left_nonneg, right_pos);
    if stage.guard(fast, miss).is_none() {
        return Step::Unresolved;
    }
    let result = stage.int_remainder(left, right);
    define_int(stage, frame, destination, result)
}

/// The binary64 `left % right`: the integral remainder where it answers, else `%` of the two Numbers.
#[inline(always)]
fn binary64_remainder<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right): (S::Word, S::Word),
) -> Step<S::Word, F::Control> {
    // A pair the integral remainder does not answer (a fraction, a zero divisor, `-0`) takes
    // the binary64 remainder, which is `%` for every pair of Numbers.
    let (result, inexact) = stage.integral_remainder(left, right);
    let result = stage.choose(
        inexact,
        #[inline(always)]
        |stage| stage.float_remainder(left, right),
        #[inline(always)]
        |_| result,
    );
    define_number(stage, frame, destination, result)
}

/// The int32 `left % right`, leaving at a zero divisor (unless `divisor_nonzero`) and at a zero with a negative
/// dividend where `zero` asks for the exit.
#[inline(always)]
fn int32_remainder<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right): (S::Word, S::Word),
    (zero, divisor_nonzero): (NegativeZero, bool),
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    if !divisor_nonzero {
        let zero_divisor = stage.i32_is_zero(right);
        if stage.guard_false(zero_divisor, miss).is_none() {
            return Step::Unresolved;
        }
    }
    let result = stage.int_remainder(left, right);
    if zero == NegativeZero::Exit {
        let is_zero = stage.i32_is_zero(result);
        let negative = stage.i32_is_negative(left);
        let negative_zero = stage.both(is_zero, negative);
        if stage.guard_false(negative_zero, miss).is_none() {
            return Step::Unresolved;
        }
    }
    define_int(stage, frame, destination, result)
}

/// `left % right` of two Number operands, as a binary64 word. Where both are int32 at run time,
/// the divisor is nonzero and the dividend is non-negative, the remainder is one `idiv` and a
/// conversion of its int32 result: a non-negative dividend's remainder is never `-0` and needs
/// no fmod. Every other pair takes the binary64 remainder. `None` where an operand is no Number,
/// which leaves the row.
#[inline(always)]
fn remainder_number<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    left: Operand,
    right: Operand,
) -> Option<S::Word> {
    // A pair match rather than `Option::zip`, whose instance stays out of line across crates.
    let (Some((left_int, left_test)), Some((right_int, right_test))) =
        (fast_int(stage, frame, left), fast_int(stage, frame, right))
    else {
        return remainder_float(stage, frame, left, right);
    };
    let divisor_nonzero = stage.i32_is_zero(right_int);
    let divisor_nonzero = stage.not(divisor_nonzero);
    let dividend_negative = stage.i32_is_negative(left_int);
    let mut fast = stage.not(dividend_negative);
    fast = stage.both(fast, divisor_nonzero);
    for test in [left_test, right_test].into_iter().flatten() {
        fast = stage.both(fast, test);
    }
    stage.choose_leaving(
        fast,
        #[inline(always)]
        |stage| {
            let remainder = stage.int_remainder(left_int, right_int);
            Some(stage.i32_to_f64(remainder))
        },
        #[inline(always)]
        |stage| remainder_float(stage, frame, left, right),
    )
}

/// `left % right` of two binary64 operands (`float_word`), the general remainder.
#[inline(always)]
fn remainder_float<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    left: Operand,
    right: Operand,
) -> Option<S::Word> {
    let (left, right) = operands(stage, frame, left, right, Domain::Float64)?;
    Some(stage.float_remainder(left, right))
}
