//! Staged numeric tests: int32 arithmetic.

use super::*;

#[test]
fn staged_int32_arithmetic_matches_the_interpreter_results() {
    use NumberArithmetic::{Add, Multiply, Subtract};
    for (left, right, operation, expected) in [
        (2, 3, Add, 5),
        (-7, 4, Add, -3),
        (2, 3, Subtract, -1),
        (-7, -4, Subtract, -3),
        (6, 7, Multiply, 42),
        (-6, 7, Multiply, -42),
    ] {
        let result = concrete_arithmetic(
            NumberWord::Int(left),
            NumberWord::Int(right),
            operation,
            Domain::Int32,
            Overflow::Exit,
        );
        assert_eq!(
            result,
            Some(NumberWord::Int(expected)),
            "{operation:?} {left} {right}"
        );
    }
}

fn check_staged_int32_overflow_leaves_wraps_or_widens() {
    assert_eq!(
        concrete_arithmetic(
            NumberWord::Int(0),
            NumberWord::Int(-1),
            NumberArithmetic::Multiply,
            Domain::Int32,
            Overflow::Exit
        ),
        None
    );
}

#[test]
fn staged_int32_overflow_leaves_wraps_or_widens() {
    let max = i32::MAX;
    assert_eq!(
        concrete_arithmetic(
            NumberWord::Int(max),
            NumberWord::Int(1),
            NumberArithmetic::Add,
            Domain::Int32,
            Overflow::Exit
        ),
        None
    );
    assert_eq!(
        concrete_arithmetic(
            NumberWord::Int(max),
            NumberWord::Int(1),
            NumberArithmetic::Add,
            Domain::Int32,
            Overflow::Wrap
        ),
        Some(NumberWord::Int(i32::MIN))
    );
    assert_eq!(
        concrete_arithmetic(
            NumberWord::Int(max),
            NumberWord::Int(1),
            NumberArithmetic::Add,
            Domain::Int32,
            Overflow::Widen
        ),
        Some(NumberWord::Float(f64::from(max) + 1.0))
    );
    check_staged_int32_overflow_leaves_wraps_or_widens();
}

#[test]
fn staged_int32_zero_product_widens_to_negative_zero() {
    let widened = concrete_arithmetic(
        NumberWord::Int(0),
        NumberWord::Int(-1),
        NumberArithmetic::Multiply,
        Domain::Int32,
        Overflow::Widen,
    );
    assert!(
        matches!(widened, Some(NumberWord::Float(value)) if value == 0.0 && value.is_sign_negative())
    );
}

#[test]
fn staged_increments_are_int32_sums_with_one() {
    assert_eq!(
        concrete_increment(41, false, Overflow::Exit),
        Some(NumberWord::Int(42))
    );
    assert_eq!(
        concrete_increment(-41, true, Overflow::Exit),
        Some(NumberWord::Int(-42))
    );
    assert_eq!(concrete_increment(i32::MAX, false, Overflow::Exit), None);
    assert_eq!(concrete_increment(i32::MIN, true, Overflow::Exit), None);
    assert_eq!(
        concrete_increment(i32::MAX, false, Overflow::Wrap),
        Some(NumberWord::Int(i32::MIN))
    );
    assert_eq!(
        concrete_increment(i32::MIN, true, Overflow::Widen),
        Some(NumberWord::Float(f64::from(i32::MIN) - 1.0))
    );
}

#[test]
fn staged_int32_remainder_is_the_number_remainder_or_leaves() {
    let edges = [7, -7, 0, 1, -1, 3, -3, i32::MAX, i32::MIN];
    for left in edges {
        for right in edges {
            let number = f64::from(left) % f64::from(right);
            let float = concrete_remainder(
                NumberWord::Int(left),
                NumberWord::Int(right),
                Domain::Float64,
            );
            assert_eq!(
                float.map(|word| match word {
                    NumberWord::Float(value) => value.to_bits(),
                    _ => 0,
                }),
                Some(number.to_bits()),
                "{left} % {right} as binary64"
            );
            // An int32 result is exactly the Number's; NaN and `-0` are no int32 and leave.
            let expected = (number.is_finite() && !(number == 0.0 && number.is_sign_negative()))
                .then_some(NumberWord::Int(number as i32));
            assert_eq!(
                concrete_remainder(NumberWord::Int(left), NumberWord::Int(right), Domain::Int32),
                expected,
                "{left} % {right}"
            );
        }
    }
}

#[test]
fn an_int32_product_keeps_its_zero_only_where_its_sign_is_ignored() {
    let product = |zero, overflow| {
        concrete_arithmetic_zero(
            NumberWord::Int(-1),
            NumberWord::Int(0),
            NumberArithmetic::Multiply,
            (Domain::Int32, overflow),
            zero,
        )
    };
    assert_eq!(
        product(NegativeZero::Exit, Overflow::Exit),
        None,
        "a negative zero is no int32"
    );
    assert_eq!(
        product(NegativeZero::Ignore, Overflow::Exit),
        Some(NumberWord::Int(0))
    );
    assert_eq!(
        product(NegativeZero::Ignore, Overflow::Wrap),
        Some(NumberWord::Int(0))
    );
    let widened = product(NegativeZero::Ignore, Overflow::Widen);
    assert!(
        matches!(widened, Some(NumberWord::Float(bits)) if bits.is_sign_negative()),
        "widening keeps the Number's sign: {widened:?}"
    );
}
