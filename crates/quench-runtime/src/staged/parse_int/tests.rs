use super::decimal_int32;

fn parse(text: &str) -> Option<i32> {
    decimal_int32(text.encode_utf16())
}

#[test]
fn digits_with_sign_and_leading_whitespace_fit_int32() {
    assert_eq!(parse("42"), Some(42));
    assert_eq!(parse("  \t7"), Some(7));
    assert_eq!(parse("+15"), Some(15));
    assert_eq!(parse("-15"), Some(-15));
    assert_eq!(parse("+0"), Some(0));
    assert_eq!(parse("010"), Some(10));
    assert_eq!(parse("2147483647"), Some(i32::MAX));
    assert_eq!(parse("-2147483648"), Some(i32::MIN));
}

#[test]
fn every_other_text_leaves() {
    for text in [
        "",
        "   ",
        "-",
        "-0",
        "2147483648",
        "-2147483649",
        "12px",
        "1 2",
        "0x1f",
        "1.5",
        "- 3",
        "\u{a0}4",
        "9999999999",
    ] {
        assert_eq!(parse(text), None, "{text:?}");
    }
}
