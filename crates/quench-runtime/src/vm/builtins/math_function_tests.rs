use super::*;

#[test]
fn math_functions_are_the_math_natives() {
    let rows = crate::vm::native_rows::Holder::Math.rows();
    for row in rows {
        assert!(row.native.is_math_function(), "Math.{}", row.name);
    }
    for native in (0..Native::COUNT)
        .filter_map(Native::from_discriminant)
        .filter(|native| native.is_math_function())
    {
        assert!(
            rows.iter().any(|row| row.native == native),
            "{native:?} is a Math function"
        );
    }
}
