//! Exact (Lua) math intrinsics (`sqrt`, `abs`, `floor`, `ceil`, `min`, `max`), preserving integer vs float subtypes.

use crate::staged::math::FloatUnary;
use crate::staged::{Float64, Int32};
use super::*;

/// Lua exact `math.{sqrt,abs,floor,ceil}` preserving integer vs float subtypes and exact values.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn exact_math<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: MathOperation,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    match op.operation {
        FloatUnary::Sqrt => exact_sqrt(stage, frame, op.destination, op.source, miss),
        FloatUnary::Floor | FloatUnary::Ceil => exact_round(stage, frame, op, miss),
        FloatUnary::Abs => exact_abs(stage, frame, op.destination, op.source, miss),
        _ => Step::Unresolved,
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_sqrt<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Operand,
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    let Some(value) = frame.number_operand(stage, source, miss).map(Float64::word) else {
        return Step::Unresolved;
    };
    let result = super::super::super::math::unary(stage, FloatUnary::Sqrt, value);
    if let Some(fact) = frame.tagged_number_fact() {
        let boxed = stage.box_float(Float64::of_row(result));
        frame.write(stage, destination, boxed, fact);
        return Step::Value(boxed);
    }
    define_number(stage, frame, destination, result)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_round<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: MathOperation,
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    if let Some((int_word, None)) = fast_int(stage, frame, op.source) {
        return define_int(stage, frame, op.destination, int_word);
    }
    let Some(int) = round_to_int32(stage, frame, op, miss) else {
        return Step::Unresolved;
    };
    define_int(stage, frame, op.destination, int)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn round_to_int32<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: MathOperation,
    miss: S::Miss,
) -> Option<S::Word> {
    let value = frame.number_operand(stage, op.source, miss)?.word();
    let rounded = super::super::super::math::unary(stage, op.operation, value);
    let int = stage.to_int32(rounded, miss)?;
    let back = stage.i32_to_f64(int);
    let fits = stage.float_eq(back, rounded);
    stage.guard(fits, miss)?;
    Some(int)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn abs_int32<S: NumericStage>(
    stage: &mut S,
    int: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let safe = stage.ne_imm(int, u64::from(i32::MIN as u32));
    stage.guard(safe, miss)?;
    let zero = stage.i32_constant(0);
    let neg = stage.int_wrapping(NumberArithmetic::Subtract, zero, int);
    let is_neg = stage.i32_is_negative(int);
    Some(stage.select(is_neg, neg, int))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn abs_float_boxed<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    let value = super::super::operands::float_word(stage, frame, source, miss)?.word();
    let result = super::super::super::math::unary(stage, FloatUnary::Abs, value);
    Some(stage.box_float(Float64::of_row(result)))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_abs_tagged<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    let boxes = frame.boxes_ints();
    match fast_int(stage, frame, source) {
        Some((int_word, None)) => abs_int32(stage, int_word, miss)
            .map(|word| super::super::frame::box_int_word(stage, boxes, word)),
        Some((int_word, Some(is_int))) => stage.choose_leaving(
            is_int,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| {
                let abs = abs_int32(stage, int_word, miss)?;
                Some(super::super::frame::box_int_word(stage, boxes, abs))
            },
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| abs_float_boxed(stage, frame, source, miss),
        ),
        None => abs_float_boxed(stage, frame, source, miss),
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_abs<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Operand,
    miss: S::Miss,
) -> Step<S::Word, F::Control> {
    let Some(fact) = frame.tagged_number_fact() else {
        let Some(int) = frame.int_operand(stage, source, miss).map(Int32::word) else {
            return Step::Unresolved;
        };
        return match abs_int32(stage, int, miss) {
            Some(word) => define_int(stage, frame, destination, word),
            None => Step::Unresolved,
        };
    };
    match exact_abs_tagged(stage, frame, source, miss) {
        Some(word) => {
            frame.write(stage, destination, word, fact);
            Step::Value(word)
        }
        None => Step::Unresolved,
    }
}

/// Lua exact `math.min` / `math.max` preserving ties (`1` vs `1.0`), `-0.0`, NaN and int vs float subtypes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn exact_extreme<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: ExtremeOperation,
) -> Step<S::Word, F::Control> {
    let rel = if op.maximum {
        NumberRelation::GreaterThan
    } else {
        NumberRelation::LessThan
    };
    let Some(fact) = frame.tagged_number_fact() else {
        let Some((left, right)) = operands(stage, frame, op.left, op.right, Domain::Int32) else {
            return Step::Unresolved;
        };
        let take_right = stage.relation(rel, Domain::Int32, right, left);
        let chosen = stage.select(take_right, right, left);
        return define_int(stage, frame, op.destination, chosen);
    };
    let Some(word) = exact_tagged_extreme(stage, frame, op, rel) else {
        return Step::Unresolved;
    };
    frame.write(stage, op.destination, word, fact);
    Step::Value(word)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exact_tagged_extreme<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: ExtremeOperation,
    rel: NumberRelation,
) -> Option<S::Word> {
    let left_word = tagged_operand(stage, frame, op.left)?;
    let right_word = tagged_operand(stage, frame, op.right)?;
    let (left_f, right_f) = operands(stage, frame, op.left, op.right, Domain::Float64)?;
    let take_right = stage.relation(rel, Domain::Float64, right_f, left_f);
    Some(stage.select(take_right, right_word, left_word))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn tagged_operand<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operand: Operand,
) -> Option<S::Word> {
    match frame.constant_operand(operand) {
        Some(value) => Some(stage.constant(value.to_bits())),
        None => frame.operand_word(stage, operand),
    }
}
