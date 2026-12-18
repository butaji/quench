#[test]
fn a_composition_is_a_row_with_the_same_exits() {
    let run = |x: i32| {
        specialize_rows!(Ok(x) =>
            specialize_rows!(Ok(x) => Ok(x + 1), x.checked_mul(2).ok_or("overflow")),
            if x < 0 { Err("branch") } else { Ok(x) },
            Ok(x / 2),
        )
    };
    assert_eq!(run(3), Ok(4));
    assert_eq!(run(-2), Err("branch"));
    assert_eq!(run(i32::MAX - 1), Err("overflow"));
}
