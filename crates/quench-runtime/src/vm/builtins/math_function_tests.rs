use super::*;

#[test]
fn math_functions_are_the_math_natives() {
    for (name, native) in MATH_FUNCTIONS {
        assert!(native.is_math_function(), "Math.{name}");
    }
    for native in (0..Native::COUNT)
        .filter_map(Native::from_discriminant)
        .filter(|native| native.is_math_function())
    {
        assert!(
            MATH_FUNCTIONS.iter().any(|(_, listed)| *listed == native),
            "{native:?} is a Math function"
        );
    }
}
