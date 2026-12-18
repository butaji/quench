//! printf conversions against lua5.4's `string.format` output.

use super::*;

fn render(spec: &str, n: Num) -> String {
    let raw = &spec.as_bytes()[1..spec.len() - 1];
    let letter = spec.as_bytes()[spec.len() - 1];
    let d = directive(raw, letter).expect("valid spec");
    String::from_utf8(number(&d, n).expect("number conversion")).unwrap()
}

#[test]
fn number_conversions_match_lua() {
    let cases: &[(&str, Num, &str)] = &[
        ("%5.2f", Num::Float(3.1415899999999999), " 3.14"),
        ("%-8.3e", Num::Float(1234.5), "1.234e+03"),
        ("%+g", Num::Float(2.5), "+2.5"),
        ("%010.3f", Num::Float(-3.5), "-00003.500"),
        ("%#.0f", Num::Float(2.0), "2."),
        ("%a", Num::Float(1.0), "0x1p+0"),
        ("%A", Num::Float(3.0), "0X1.8P+1"),
        ("%.3a", Num::Float(1.0), "0x1.000p+0"),
        ("%.0a", Num::Float(1.5), "0x2p+0"),
        ("%.1a", Num::Float(1.96875), "0x2.0p+0"),
        ("%e", Num::Float(0.0), "0.000000e+00"),
        ("%g", Num::Float(1.0000000000000001e-05), "1e-05"),
        ("%G", Num::Float(1.0000000000000001e-05), "1E-05"),
        ("%.3g", Num::Float(1234567.0), "1.23e+06"),
        ("%#g", Num::Float(1.0), "1.00000"),
        ("%5.1g", Num::Float(0.00012339999999999999), "0.0001"),
        ("%d", Num::Int(-42), "-42"),
        ("%5d", Num::Int(42), "   42"),
        ("%-5d", Num::Int(42), "42   "),
        ("%05d", Num::Int(-42), "-0042"),
        ("%+d", Num::Int(5), "+5"),
        ("% d", Num::Int(5), " 5"),
        ("%.3d", Num::Int(7), "007"),
        ("%x", Num::Int(255), "ff"),
        ("%#X", Num::Int(255), "0XFF"),
        ("%o", Num::Int(8), "10"),
        ("%#o", Num::Int(8), "010"),
        ("%u", Num::Int(-1), "18446744073709551615"),
        ("%.0d", Num::Int(0), ""),
        ("%#x", Num::Int(0), "0"),
        ("%10.4f", Num::Float(3.1415926535897931), "    3.1416"),
        ("%.14g", Num::Float(0.10000000000000001), "0.1"),
        ("%e", Num::Float(1.0000000000000001e+300), "1.000000e+300"),
        ("%f", Num::Float(1e+20), "100000000000000000000.000000"),
        ("%.2f", Num::Float(0.125), "0.12"),
        ("%.0f", Num::Float(0.5), "0"),
        ("%.0f", Num::Float(1.5), "2"),
        ("%f", Num::Float(f64::INFINITY), "inf"),
        ("%f", Num::Float(f64::NEG_INFINITY), "-inf"),
        ("%010f", Num::Float(f64::INFINITY), "       inf"),
        ("%-6g", Num::Float(0.5), "0.5   "),
        ("%.10e", Num::Float(0.66666666666666663), "6.6666666667e-01"),
        ("%08.3e", Num::Float(-12.5), "-1.250e+01"),
        ("%x", Num::Int(-1), "ffffffffffffffff"),
        ("%X", Num::Int(3735928559), "DEADBEEF"),
        ("%.3d", Num::Int(-7), "-007"),
        ("%+.2e", Num::Float(0.0), "+0.00e+00"),
        ("%.1e", Num::Float(9.9600000000000009), "1.0e+01"),
        ("%g", Num::Float(100000.0), "100000"),
        ("%g", Num::Float(1000000.0), "1e+06"),
        ("%.0e", Num::Float(15.0), "2e+01"),
        ("%#.3x", Num::Int(1), "0x001"),
    ];
    for &(spec, n, want) in cases {
        assert_eq!(render(spec, n), want, "{spec}");
    }
}

#[test]
fn invalid_specs_are_lua_errors() {
    assert_eq!(directive(b"#", b'd').unwrap_err(), "invalid conversion specification: '%#d'");
    assert_eq!(directive(b"123", b'd').unwrap_err(), "invalid conversion specification: '%123d'");
    assert_eq!(directive(b"", b'y').unwrap_err(), "invalid conversion '%y' to 'format'");
    assert_eq!(directive(b"10", b'q').unwrap_err(), "specifier '%q' cannot have modifiers");
    assert!(directive(b"3", b'c').is_ok() && directive(b".3", b'c').is_err());
}
