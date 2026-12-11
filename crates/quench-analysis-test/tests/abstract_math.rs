//! The Math rows on the abstract stage: `call_native::math_of_operands` over binary64 words whose
//! Numbers an interval says, so a rounding, a magnitude or an extreme keeps a bounded interval.

use quench_runtime::staged::abstract_stage::{Abstract, AbstractValue};
use quench_runtime::staged::call_native::{MathCall, math_of_operands};
use quench_runtime::staged::math::FloatUnary;
use quench_runtime::typed_ir::{IntRange, Reals};

fn span(low: f64, high: f64) -> AbstractValue {
    AbstractValue::number(Reals::of(low).hull(Reals::of(high)))
}

fn math(call: MathCall, operands: &[AbstractValue]) -> Reals {
    let (_, result) = math_of_operands(&mut Abstract::default(), call, operands).unwrap();
    result.reals()
}

#[test]
fn a_floor_of_an_interval_is_the_int32s_its_bounds_round_to() {
    let floor = math(MathCall::Unary(FloatUnary::Floor), &[span(-2.5, 7.9)]);
    assert_eq!(floor.int32(), Some(IntRange { min: -3, max: 7 }));
}

#[test]
fn a_ceil_reaching_into_minus_one_to_zero_may_be_negative_zero() {
    let ceil = math(MathCall::Unary(FloatUnary::Ceil), &[span(-0.5, 3.2)]);
    assert!(ceil.negative_zero && ceil.int32().is_none());
    let positive = math(MathCall::Unary(FloatUnary::Ceil), &[span(0.5, 3.2)]);
    assert_eq!(positive.int32(), Some(IntRange { min: 1, max: 4 }));
}

#[test]
fn a_magnitude_starts_at_zero_where_the_interval_crosses_it() {
    let abs = math(MathCall::Unary(FloatUnary::Abs), &[span(-6.0, 2.0)]);
    assert_eq!((abs.low, abs.high, abs.negative_zero), (0.0, 6.0, false));
}

#[test]
fn a_square_root_of_a_negative_member_may_be_nan() {
    let root = math(MathCall::Unary(FloatUnary::Sqrt), &[span(-1.0, 16.0)]);
    assert_eq!((root.low, root.high, root.nan), (0.0, 4.0, true));
}

#[test]
fn an_extreme_of_int32s_is_an_int32_between_their_bounds() {
    let maximum = math(MathCall::Extreme(true), &[span(0.0, 5.0), span(3.0, 9.0)]);
    assert_eq!(maximum.int32(), Some(IntRange { min: 3, max: 9 }));
    let minimum = math(MathCall::Extreme(false), &[span(0.0, 5.0), span(3.0, 9.0)]);
    assert_eq!(minimum.int32(), Some(IntRange { min: 0, max: 5 }));
}
