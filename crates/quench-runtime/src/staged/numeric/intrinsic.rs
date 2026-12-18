//! The Math rows: a Math function of one Number, `Math.max` and `Math.min` of two, and `Math.imul` of two int32s.

use super::super::Float64;
use super::*;

#[path = "intrinsic/exact.rs"]
mod exact;

/// The Math function `operation` of one Number `source`, as a double or exact Lua number.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn math<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: MathOperation,
) -> Step<S::Word, F::Control> {
    if op.mode == ArithmeticMode::Exact {
        return exact::exact_math(stage, frame, op);
    }
    let MathOperation {
        destination,
        source,
        operation,
        mode: _,
    } = op;
    let miss = frame.miss();
    let Some(value) = frame.number_operand(stage, source, miss).map(Float64::word) else {
        return Step::Unresolved;
    };
    let result = super::super::math::unary(stage, operation, value);
    define_number(stage, frame, destination, result)
}

/// `Math.max` or `Math.min` of two Numbers; any other operand leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn extreme<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: ExtremeOperation,
) -> Step<S::Word, F::Control> {
    if op.mode == ArithmeticMode::Exact {
        return exact::exact_extreme(stage, frame, op);
    }
    let ExtremeOperation {
        destination,
        left,
        right,
        maximum,
        mode: _,
    } = op;
    let Some((left, right)) = operands(stage, frame, left, right, Domain::Float64) else {
        return Step::Unresolved;
    };
    let result = super::super::math::extreme(stage, maximum, left, right);
    define_number(stage, frame, destination, result)
}

/// `Math.imul` of two int32s: their wrapping product, `math::multiply`; any other operand leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn imul<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: ImulOperation,
) -> Step<S::Word, F::Control> {
    let ImulOperation {
        destination,
        left,
        right,
    } = op;
    let Some((left, right)) = operands(stage, frame, left, right, Domain::Int32) else {
        return Step::Unresolved;
    };
    let result = super::super::math::multiply(stage, left, right);
    define_int(stage, frame, destination, result)
}
