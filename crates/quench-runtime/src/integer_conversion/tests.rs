use super::*;

#[test]
fn relative_index_clamps_like_the_spec() {
    let cases = [
        (f64::NAN, 5, 0),
        (-0.0, 5, 0),
        (f64::NEG_INFINITY, 5, 0),
        (f64::INFINITY, 5, 5),
        (-1.9, 5, 4),
        (-9.0, 5, 0),
        (2.9, 5, 2),
        (9.0, 5, 5),
        (-0.5, 5, 0),
    ];
    for (number, len, expected) in cases {
        assert_eq!(relative_index(number, len), expected, "{number}");
    }
    assert!(to_integer_or_infinity(-0.5).is_sign_positive());
    assert_eq!(to_length(f64::INFINITY), 9_007_199_254_740_991);
    assert_eq!(
        (to_length(f64::NAN), to_length(-3.0), to_length(2.9)),
        (0, 0, 2)
    );
    assert_eq!(to_index(-0.5), Some(0));
    assert_eq!(
        (to_index(f64::NAN), to_index(-1.0), to_index(f64::INFINITY)),
        (Some(0), None, None)
    );
    assert_eq!(to_index(9_007_199_254_740_992.0), None);
}
