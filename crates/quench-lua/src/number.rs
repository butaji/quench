//! Lua numerals (manual §2.1): decimal per C `strtod`, hexadecimal with an optional fraction
//! and binary exponent `p`.

/// Bits one hexadecimal fraction digit moves the binary exponent by.
const HEX_DIGIT_BITS: i32 = 4;

/// The base of a hexadecimal numeral's binary exponent.
const BINARY_BASE: f64 = 2.0;

/// The value of a numeral, or `None` when it is malformed.
pub fn parse_numeral(text: &str) -> Option<f64> {
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => parse_hex(hex),
        None => text.parse::<f64>().ok().filter(|_| !text.contains(['i', 'n', 'I', 'N'])),
    }
}

fn parse_hex(text: &str) -> Option<f64> {
    const HEX_RADIX: u32 = 16;
    let (mantissa, exponent) = match text.find(['p', 'P']) {
        Some(at) => (&text[..at], text[at + 1..].parse::<i32>().ok()?),
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    let mut value = 0.0_f64;
    for digit in whole.chars().chain(fraction.chars()) {
        value = value * f64::from(HEX_RADIX) + f64::from(digit.to_digit(HEX_RADIX)?);
    }
    let scale = exponent - HEX_DIGIT_BITS * i32::try_from(fraction.len()).ok()?;
    Some(value * BINARY_BASE.powi(scale))
}
