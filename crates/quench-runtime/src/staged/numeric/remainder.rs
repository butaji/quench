//! The remainder rows: `%` of two Numbers, with the int32 remainder where it is an int32 and the binary64 one
//! otherwise.

use super::*;

/// `left % right` in `domain`: an int32 remainder leaves at a zero divisor (NaN) and at a zero with a negative
/// dividend (`-0`, `i32::MIN % -1` included).
#[cfg_attr(not(quench_unoptimized), inline(always))]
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

#[cfg_attr(not(quench_unoptimized), inline(always))]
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

#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.float_remainder(left, right),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |_| result,
    );
    define_number(stage, frame, destination, result)
}

/// The int32 `left % right`, leaving at a zero divisor (unless `divisor_nonzero`) and at a zero with a negative
/// dividend where `zero` asks for the exit.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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

