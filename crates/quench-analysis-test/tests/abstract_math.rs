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

mod common;

/// Inspect the call effect itself. A known result type alone cannot
/// authorize replacing a call that could coerce an object or run user code.
fn folded(expression: &str) -> Option<f64> {
    use quench_runtime::staged::abstract_frame::Effect;
    let source = format!("function run(x) {{ return {expression}; }}");
    let body = common::solved(&source, "run");
    body.before.iter().flatten().find_map(|row| match row.effect {
        Some(Effect::Constant(value)) => value.as_number(),
        _ => None,
    })
}

#[test]
fn exact_math_arguments_run_the_concrete_row() {
    for (expression, expected) in [
        ("Math.exp(0)", 1.0_f64),
        ("Math.sqrt(9)", 3.0),
        ("Math.floor(3.75)", 3.0),
        ("Math.imul(-3, 7)", -21.0),
        ("Math.ceil(-0.5)", -0.0),
        ("Math.pow(2, 10)", 1024.0),
    ] {
        assert_eq!(folded(expression).map(f64::to_bits), Some(expected.to_bits()), "{expression}");
    }
    assert!(folded("Math.sqrt(-1)").is_some_and(f64::is_nan));
}

#[test]
fn a_math_spelling_does_not_prove_a_pure_call() {
    for expression in [
        "Math.exp(x)",
        "Math.random()",
        "Math.sqrt({valueOf() { return 9; }})",
        "(x ? Math.exp : Math.sqrt)(1)",
        "(x ? Math.sqrt : undefined)(4)",
        "(Math.sqrt = x, Math.sqrt(9))",
    ] {
        assert_eq!(folded(expression), None, "{expression}");
    }
}

#[test]
fn residual_math_requires_a_numeric_argument_and_an_emittable_row() {
    use quench_runtime::staged::abstract_frame::Effect;
    for (expr, expected) in [
        ("Math.sqrt(x | 0)", true),
        ("Math.imul(x | 0, 3)", true),
        ("Math.clz32(x | 0)", true),
        ("Math.exp(x | 0)", false),
        ("Math.max(x, 3)", false),
        ("Math.sqrt(x)", false),
    ] {
        let body = common::solved(&format!("function run(x) {{ return {expr}; }}"), "run");
        let residual = body.before.iter().flatten().any(|row| matches!(row.effect, Some(Effect::Math { .. })));
        assert_eq!(residual, expected, "{expr}");
    }
}

#[test]
fn residual_math_retains_the_interval_proved_by_the_interpreter_row() {
    let body = common::solved("function run(x) { return Math.max(0, Math.imul(x | 0, 1)); }", "run");
    let numbers = body.returned.value.reals();
    assert_eq!((numbers.low, numbers.high), (0.0, f64::from(i32::MAX)));
}

#[test]
fn the_extremum_row_accepts_a_single_residual_operand() {
    use quench_runtime::staged::abstract_frame::Effect;
    let body = common::solved("function run(x) { return Math.min(x | 0); }", "run");
    assert!(body.before.iter().flatten().any(|row| matches!(
        row.effect,
        Some(Effect::Math { second: None, .. })
    )));
}
