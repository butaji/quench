use super::*;

fn call(call: MathCall, args: &[Value]) -> Option<Value> {
    concrete_math_call(call, args)
}

#[test]
fn the_identity_admission_is_one_compare_of_the_callee_word() {
    assert!(concrete_admit_identity(7, 7));
    assert!(!concrete_admit_identity(7, 8));
}

#[test]
fn abs_keeps_int32s_but_the_minimum_and_boxes_doubles() {
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Abs), &[Value::integer(-5)]),
        Some(Value::integer(5))
    );
    assert_eq!(
        call(
            MathCall::Unary(FloatUnary::Abs),
            &[Value::integer(i32::MIN)]
        ),
        Some(Value::number(2_147_483_648.0))
    );
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Abs), &[Value::number(-0.0)]),
        Some(Value::integer(0))
    );
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Abs), &[Value::number(-2.5)]),
        Some(Value::number(2.5))
    );
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Abs), &[Value::UNDEFINED]),
        None
    );
}

#[test]
fn unary_functions_box_as_value_number_and_take_exactly_one_argument() {
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Sqrt), &[Value::integer(16)]),
        Some(Value::integer(4))
    );
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Floor), &[Value::number(-0.5)]),
        Some(Value::integer(-1))
    );
    assert!(
        call(MathCall::Unary(FloatUnary::Sqrt), &[Value::integer(-1)])
            .is_some_and(|value| value.as_number().is_some_and(f64::is_nan))
    );
    assert_eq!(call(MathCall::Unary(FloatUnary::Sqrt), &[]), None);
    assert_eq!(
        call(
            MathCall::Unary(FloatUnary::Sqrt),
            &[Value::integer(1), Value::integer(2)]
        ),
        None
    );
}

#[test]
fn round_takes_halves_up_and_keeps_zeros_as_they_are() {
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Round), &[Value::number(2.5)]),
        Some(Value::integer(3))
    );
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Round), &[Value::number(-2.5)]),
        Some(Value::integer(-2))
    );
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Round), &[Value::number(-0.2)]).map(Value::to_bits),
        Some(Value::number(-0.0).to_bits())
    );
    assert_eq!(
        call(MathCall::Unary(FloatUnary::Round), &[Value::number(-0.0)]).map(Value::to_bits),
        Some(Value::number(-0.0).to_bits())
    );
}

#[test]
fn sign_keeps_nan_and_zeros_and_maps_the_rest_to_a_unit() {
    let sign = MathCall::Unary(FloatUnary::Sign);
    assert_eq!(call(sign, &[Value::number(-3.5)]), Some(Value::integer(-1)));
    assert_eq!(call(sign, &[Value::integer(9)]), Some(Value::integer(1)));
    assert_eq!(
        call(sign, &[Value::number(-0.0)]).map(Value::to_bits),
        Some(Value::number(-0.0).to_bits())
    );
    assert_eq!(call(sign, &[Value::NAN]), Some(Value::NAN));
}

#[test]
fn clz32_counts_the_low_32_bits_of_the_toint32() {
    assert_eq!(
        call(MathCall::LeadingZeros, &[Value::integer(1)]),
        Some(Value::integer(31))
    );
    assert_eq!(
        call(MathCall::LeadingZeros, &[Value::integer(0)]),
        Some(Value::integer(32))
    );
    assert_eq!(
        call(
            MathCall::LeadingZeros,
            &[Value::number(4_294_967_296.0 + 1.0)]
        ),
        Some(Value::integer(31))
    );
}

#[test]
fn extremes_order_int32s_and_numbers_and_fold_from_their_identity() {
    assert_eq!(
        call(
            MathCall::Extreme(true),
            &[Value::integer(3), Value::integer(-7)]
        ),
        Some(Value::integer(3))
    );
    assert_eq!(
        call(
            MathCall::Extreme(false),
            &[Value::integer(3), Value::integer(-7)]
        ),
        Some(Value::integer(-7))
    );
    assert_eq!(
        call(
            MathCall::Extreme(false),
            &[Value::integer(0), Value::number(-0.0)]
        )
        .map(Value::to_bits),
        Some(Value::number(-0.0).to_bits())
    );
    assert_extreme_edge_cases();
}

#[test]
fn imul_wraps_the_toint32_product_and_reads_a_missing_argument_as_zero() {
    assert_eq!(
        call(
            MathCall::Imul,
            &[Value::integer(0x7fff_ffff), Value::integer(2)]
        ),
        Some(Value::integer(-2))
    );
    assert_eq!(
        call(
            MathCall::Imul,
            &[Value::number(4_294_967_297.0), Value::number(3.9)]
        ),
        Some(Value::integer(3))
    );
    assert_eq!(
        call(MathCall::Imul, &[Value::integer(5)]),
        Some(Value::integer(0))
    );
    assert_eq!(call(MathCall::Imul, &[]), Some(Value::integer(0)));
    assert_eq!(call(MathCall::Imul, &[Value::UNDEFINED]), None);
}

#[test]
fn binary_functions_read_a_missing_argument_as_nan() {
    let pow = MathCall::Binary(crate::staged::math::power);
    assert_eq!(
        call(pow, &[Value::integer(2), Value::integer(3)]),
        Some(Value::integer(8))
    );
    assert!(
        call(pow, &[Value::integer(2)])
            .is_some_and(|value| value.as_number().is_some_and(f64::is_nan))
    );
    assert_eq!(call(pow, &[Value::UNDEFINED, Value::integer(1)]), None);
}

/// Extremes of NaN, of no arguments and of an undefined operand.
fn assert_extreme_edge_cases() {
    assert_eq!(
        call(MathCall::Extreme(true), &[Value::integer(1), Value::NAN]),
        Some(Value::NAN)
    );
    assert_eq!(
        call(MathCall::Extreme(true), &[]),
        Some(Value::number(f64::NEG_INFINITY))
    );
    assert_eq!(
        call(MathCall::Extreme(false), &[Value::number(2.5)]),
        Some(Value::number(2.5))
    );
    assert_eq!(
        call(
            MathCall::Extreme(true),
            &[Value::integer(1), Value::UNDEFINED]
        ),
        None
    );
}
