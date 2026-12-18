
use super::*;

#[test]
fn power_of_two_is_exact_across_the_whole_range() {
    for exponent in BINARY64.subnormal_exponent()..=BINARY64.bias() {
        let (significand, scale) = binary64_parts(power_of_two(exponent));
        assert_eq!(
            (
                significand >> significand.trailing_zeros(),
                scale + significand.trailing_zeros() as i32
            ),
            (1, exponent)
        );
    }
    assert_eq!(power_of_two(BINARY64.subnormal_exponent() - 1), 0.0);
    assert_eq!(power_of_two(BINARY64.bias() + 1), f64::INFINITY);
}

#[test]
fn parts_rebuild_every_class_of_finite_value() {
    for value in [
        f64::MIN_POSITIVE,
        f64::MAX,
        5e-324,
        1e-300,
        0.1,
        1.0,
        3.0,
        2f64.powi(63),
    ] {
        let (significand, exponent) = binary64_parts(value);
        assert_eq!(significand as f64 * power_of_two(exponent), value);
    }
}
