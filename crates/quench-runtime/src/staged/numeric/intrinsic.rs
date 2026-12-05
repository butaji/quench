//! The Math rows: a Math function of one Number, `Math.max` and `Math.min` of two, and `Math.imul` of two int32s.

use super::super::Float64;
use super::*;

/// The Math function `operation` of one Number `source`, as a double.
#[inline(always)]
pub(super) fn math<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Operand,
    operation: super::super::math::FloatUnary,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let Some(value) = frame
        .number_operand(stage, source, miss)
        .map(Float64::word)
    else {
        return Step::Unresolved;
    };
    let result = super::super::math::unary(stage, operation, value);
    define_number(stage, frame, destination, result)
}

/// `Math.max` or `Math.min` of two Numbers, a double; any other operand leaves.
#[inline(always)]
pub(super) fn extreme<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right): (Operand, Operand),
    maximum: bool,
) -> Step<S::Word, F::Control> {
    let Some((left, right)) = operands(stage, frame, left, right, Domain::Float64) else {
        return Step::Unresolved;
    };
    let result = super::super::math::extreme(stage, maximum, left, right);
    define_number(stage, frame, destination, result)
}

/// `Math.imul` of two int32s: their wrapping product, `math::multiply`; any other operand leaves.
#[inline(always)]
pub(super) fn imul<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    left: Operand,
    right: Operand,
) -> Step<S::Word, F::Control> {
    let Some((left, right)) = operands(stage, frame, left, right, Domain::Int32) else {
        return Step::Unresolved;
    };
    let result = super::super::math::multiply(stage, left, right);
    define_int(stage, frame, destination, result)
}
