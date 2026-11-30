use super::*;

#[test]
fn extremes_order_signed_zeros_and_propagate_nan() {
    assert!(float_extreme(true, f64::NAN, 1.0).is_nan());
    assert!(float_extreme(false, 1.0, f64::NAN).is_nan());
    assert!(float_extreme(false, 0.0, -0.0).is_sign_negative());
    assert!(float_extreme(true, 0.0, -0.0).is_sign_positive());
    assert!(float_extreme(true, -0.0, -0.0).is_sign_negative());
    assert_eq!(float_extreme(true, 1.0, 2.0), 2.0);
    assert_eq!(float_extreme(false, 1.0, 2.0), 1.0);
}

#[test]
fn round_takes_halves_up_and_keeps_negative_zero() {
    assert_eq!(float_unary(FloatUnary::Round, 2.5), 3.0);
    assert_eq!(float_unary(FloatUnary::Round, -2.5), -2.0);
    assert!(float_unary(FloatUnary::Round, -0.2).is_sign_negative());
    assert!(float_unary(FloatUnary::Round, f64::NAN).is_nan());
}
