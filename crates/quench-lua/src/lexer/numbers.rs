//! Lua numeral grammar shared by source tokens and string conversion.
//! A token stops before the next operator. A conversion consumes the entire
//! trimmed string and includes its optional sign in the decimal range check.

use crate::ast::Span;
use crate::error::{LuaError, LuaErrorKind};
pub(super) use quench_runtime::staged::host_rows::ParsedNumber as NumLit;

pub(super) const HEX_BASE: u32 = 16;
pub(super) const DECIMAL_BASE: u8 = 10;
const DIGIT_BITS: u32 = HEX_BASE.ilog2();

pub(crate) fn parse_lua_number_str(text: &str) -> Option<NumLit> {
    evaluate(text.as_bytes(), None).map(|(value, _)| value)
}

pub(super) fn scan_number_token(
    bytes: &[u8],
    pos: &mut usize,
    col: &mut u32,
    span: Span,
) -> Result<NumLit, LuaError> {
    let (value, len) = evaluate(&bytes[*pos..], Some(b"..")).ok_or_else(|| bad_num(span))?;
    *pos += len;
    reject_trailing_ident(bytes, *pos, span)?;
    *col += len as u32;
    Ok(value)
}

/// The grammar has validated all digits, signs, points and exponents.
fn evaluate(bytes: &[u8], delimiter: Option<&[u8]>) -> Option<(NumLit, usize)> {
    let (token, integer) = super::grammar::numeral(bytes, delimiter)?;
    let value = match integer {
        Some(n) => NumLit::Int(n),
        None => floating(token)?,
    };
    Some((value, token.len()))
}

fn floating(bytes: &[u8]) -> Option<NumLit> {
    let sign = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let text = std::str::from_utf8(bytes).ok()?;
    let unsigned = &text[sign..];
    if let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        return Some(hex_number(hex, bytes[0] == b'-'));
    }
    text.parse().ok().map(NumLit::Float)
}

fn hex_number(hex: &str, negative: bool) -> NumLit {
    let (significand, exponent) = hex.split_once(['p', 'P']).unzip();
    let fraction = significand.unwrap_or(hex).split_once('.');
    let (whole, fraction) = fraction.unwrap_or((significand.unwrap_or(hex), ""));
    let power = exponent.map_or(0, |s| {
        s.parse().unwrap_or_else(|_| {
            if s.starts_with('-') {
                i32::MIN
            } else {
                i32::MAX
            }
        })
    });
    let value = eval_hex_float(whole.as_bytes(), fraction.as_bytes(), power);
    NumLit::Float(if negative { -value } else { value })
}

/// Keep the leading significant digits and one sticky bit. Combining the
/// radix point and exponent before scaling avoids intermediate overflow.
fn eval_hex_float(whole: &[u8], fraction: &[u8], exponent: i32) -> f64 {
    let mut bits = 0u64;
    let mut shift = i64::from(exponent) - fraction.len() as i64 * i64::from(DIGIT_BITS);
    for &digit in whole.iter().chain(fraction) {
        let nibble = hex_nibble(digit);
        if bits.leading_zeros() >= DIGIT_BITS {
            bits = (bits << DIGIT_BITS) | u64::from(nibble);
        } else {
            bits |= u64::from(nibble != 0);
            shift += i64::from(DIGIT_BITS);
        }
    }
    if bits == 0 {
        return 0.0;
    }
    let leading = bits.leading_zeros();
    let power = shift + i64::from(u64::BITS - 1 - leading);
    scaled(bits << leading, power)
}

/// A normalized significand with its high bit at bit 63. Round once,
/// including the reduced precision of subnormals, with ties to even.
fn scaled(bits: u64, power: i64) -> f64 {
    const MIN_NORMAL: i64 = f64::MIN_EXP as i64 - 1;
    const MIN_POWER: i64 = f64::MIN_EXP as i64 - f64::MANTISSA_DIGITS as i64;
    if power >= i64::from(f64::MAX_EXP) {
        return f64::INFINITY;
    }
    if power < MIN_POWER {
        return f64::from_bits(u64::from(
            power == MIN_POWER - 1 && bits > 1 << (u64::BITS - 1),
        ));
    }
    let drop = u64::BITS - f64::MANTISSA_DIGITS + (MIN_NORMAL - power).max(0) as u32;
    let high = bits >> drop;
    let half = 1u64 << (drop - 1);
    let low = bits & ((1u64 << drop) - 1);
    let round = low > half || (low == half && high & 1 != 0);
    // The retained leading one supplies the first exponent unit.
    let exponent = (power - MIN_NORMAL).max(0) as u64;
    f64::from_bits((exponent << (f64::MANTISSA_DIGITS - 1)) + high + u64::from(round))
}

pub(super) fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + DECIMAL_BASE,
        _ => b - b'A' + DECIMAL_BASE,
    }
}

fn reject_trailing_ident(bytes: &[u8], pos: usize, span: Span) -> Result<(), LuaError> {
    if bytes
        .get(pos)
        .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_')
    {
        return Err(bad_num(span));
    }
    Ok(())
}

fn bad_num(span: Span) -> LuaError {
    LuaError::at(span, LuaErrorKind::MalformedNumber)
}
