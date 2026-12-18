use crate::test_support::lcg_next;
use super::format;

/// The layout core's float formatting gives, which this module replaced: its digits are
/// also the shortest round-trip digits.
fn reference(value: f64) -> String {
    use crate::number_to_string::EXACT_INTEGER_MAGNITUDE;
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-Infinity" } else { "Infinity" }.into();
    }
    if value == 0.0 {
        return "0".into();
    }
    let magnitude = value.abs();
    if magnitude < EXACT_INTEGER_MAGNITUDE && value.fract() == 0.0 {
        return (value as i64).to_string();
    }
    if !(1e-6..1e21).contains(&magnitude) {
        let scientific = format!("{value:e}");
        let (mantissa, exponent) = scientific.split_once('e').unwrap();
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let exponent = exponent.parse::<i32>().unwrap();
        return format!("{mantissa}e{exponent:+}");
    }
    value.to_string()
}

#[test]
fn layout_matches_number_to_string() {
    for (value, text) in [
        (0.0, "0"),
        (-0.0, "0"),
        (1.0, "1"),
        (-1.5, "-1.5"),
        (0.1, "0.1"),
        (1e21, "1e+21"),
        (1e20, "100000000000000000000"),
        (123456789012345680000.0, "123456789012345680000"),
        (1e-6, "0.000001"),
        (1e-7, "1e-7"),
        (1.5e-7, "1.5e-7"),
        (-2.5e30, "-2.5e+30"),
        (f64::MAX, "1.7976931348623157e+308"),
        (f64::MIN_POSITIVE, "2.2250738585072014e-308"),
        (5e-324, "5e-324"),
        (f64::NAN, "NaN"),
        (f64::NEG_INFINITY, "-Infinity"),
        (9007199254740993.0, "9007199254740992"),
        (0.000123, "0.000123"),
    ] {
        assert_eq!(format(value), text, "{value:e}");
    }
}

/// The significant digits of a Number::toString text, without sign, point or exponent.
fn significant_digits(text: &str) -> usize {
    let mantissa = text.split('e').next().unwrap();
    mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .skip_while(|&digit| digit == b'0')
        .count()
        - mantissa
            .bytes()
            .rev()
            .take_while(|&byte| byte == b'0')
            .count()
}

#[test]
fn digits_round_trip_as_shortly_as_the_previous_formatter() {
    // A fixed linear congruential walk over the bit space, plus each power of ten. Core's
    // formatter rounds a tie between two shortest candidates away from even (0x4302f5a940e27caa
    // is 667082108456853.25: it wrote ...853.3, Number::toString and V8 write ...853.2), so
    // the texts are compared by round trip and digit count rather than byte for byte.
    let mut bits: u64 = 0x9E37_79B9_7F4A_7C15;
    let powers =
        (-330..=310).map(|exponent: i32| format!("1e{exponent}").parse::<f64>().unwrap());
    let walk = std::iter::repeat_with(|| f64::from_bits(lcg_next(&mut bits)));
    for value in walk.take(200_000).chain(powers) {
        let (text, previous) = (format(value), reference(value));
        if value.is_finite() {
            assert_eq!(text.parse::<f64>().unwrap(), value, "{value:e}: {text}");
        }
        assert!(
            text == previous || significant_digits(&text) == significant_digits(&previous),
            "{value:e}: {text} vs {previous}"
        );
    }
    assert_eq!(
        format(f64::from_bits(0x4302_f5a9_40e2_7caa)),
        "667082108456853.2"
    );
}

/// The AOT image's digits (`number_shortest::shortest`, which links no crate) are Ryu's for every binary64:
/// random bit patterns over the whole exponent range, subnormals and powers of two included.
#[test]
fn image_digits_match_ryu() {
    let mut bits: u64 = 0x9E37_79B9_7F4A_7C15;
    for round in 0..400_000u64 {
        lcg_next(&mut bits);
        let pattern = match round % 4 {
            0 => bits,
            1 => bits & 0x000F_FFFF_FFFF_FFFF,
            2 => bits & 0x7FF0_0000_0000_0000,
            _ => (bits & 0x7FF0_0000_0000_0000) | 1,
        };
        let value = f64::from_bits(pattern & !(1 << 63));
        if !value.is_finite() || value == 0.0 {
            continue;
        }
        let (digits, count, point) = crate::number_shortest::shortest(value);
        let mut buffer = ryu::Buffer::new();
        let (expected, expected_point) = super::decimal_digits(buffer.format_finite(value));
        assert_eq!(
            (&digits[..count], point),
            (&expected[..], expected_point),
            "{value:e}"
        );
    }
}

#[test]
fn short_decimals_match_ryu() {
    // Few-digit decimals at every scale the fixed-point fast path takes, and their
    // neighbouring doubles, which need the longest digits.
    let mut bits: u64 = 0x2545_F491_4F6C_DD1D;
    for _ in 0..300_000 {
        lcg_next(&mut bits);
        let digits = (bits >> 11) % 10u64.pow((bits % 17) as u32 + 1);
        let scale = 10f64.powi(((bits >> 5) % 24) as i32 - 8);
        let value = digits as f64 / scale;
        for value in [
            value,
            f64::from_bits(value.to_bits() + 1),
            f64::from_bits(value.to_bits().saturating_sub(1)),
        ] {
            if !(1e-6..1e21).contains(&value) || value.fract() == 0.0 {
                continue;
            }
            let mut buffer = ryu::Buffer::new();
            let shortest = buffer.format_finite(value);
            if !shortest.contains('e') {
                assert_eq!(
                    format(value),
                    shortest.strip_suffix(".0").unwrap_or(shortest),
                    "{value:e}"
                );
            }
        }
    }
}
