use super::array_index;
use crate::vm::wtf16::Units;

#[test]
fn index_spelling_is_independent_of_storage() {
    for (text, expected) in [
        ("", None),
        ("0", Some(0)),
        ("00", None),
        ("01", None),
        ("+1", None),
        ("-0", None),
        ("1.0", None),
        ("12", Some(12)),
        ("4294967294", Some(u32::MAX - 1)),
        ("4294967295", None),
        ("4294967296", None),
        ("10000000000", None),
    ] {
        let wide: Vec<_> = text.encode_utf16().collect();
        assert_eq!(array_index(text), expected);
        assert_eq!(Units::Ascii(text.as_bytes()).array_index(), expected);
        assert_eq!(Units::Latin1(text.as_bytes()).array_index(), expected);
        assert_eq!(Units::Wide(&wide).array_index(), expected);
    }
}

#[test]
fn only_ascii_decimal_units_are_digits() {
    assert_eq!(Units::Latin1(&[0xb2]).array_index(), None);
    for unit in [0x0130, 0xd800, 0xff11] {
        assert_eq!(Units::Wide(&[unit]).array_index(), None);
    }
}
