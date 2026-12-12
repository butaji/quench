//! Numeric literal parsing for Lua 5.4 integer and floating-point tokens.

use crate::ast::Span;

const MAX_DECIMAL_INT_CHARS: usize = 64;
const HEX_RADIX: f64 = 16.0;
pub(super) const HEX_BASE: u32 = 16;
const HEX_PREFIX_LEN: usize = 2;
const MAX_HEX_INT_DIGITS: usize = 16;
const HEX_ALPHA_OFFSET: u8 = 10;
const OVERFLOW_EXPONENT: i32 = 100_000;
const BIN_EXP_BASE: f64 = 2.0;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum NumLit {
    Int(i64),
    Float(f64),
}

pub(super) fn scan_number_token(
    bytes: &[u8],
    pos: &mut usize,
    col: &mut u32,
    span: Span,
) -> Result<NumLit, String> {
    let start = *pos;
    if is_hex_prefix(bytes, *pos) {
        return scan_hex_number(bytes, pos, col, span);
    }
    consume_digits(bytes, pos, col, u8::is_ascii_digit);
    let mut is_float = false;
    if bytes.get(*pos) == Some(&b'.') && bytes.get(*pos + 1).is_some_and(u8::is_ascii_digit) {
        is_float = true;
        advance(pos, col, 1);
        consume_digits(bytes, pos, col, u8::is_ascii_digit);
    } else if bytes.get(*pos) == Some(&b'.') && *pos > start && bytes.get(*pos + 1) != Some(&b'.') {
        is_float = true;
        advance(pos, col, 1);
    }
    if matches!(bytes.get(*pos), Some(b'e' | b'E')) {
        is_float = true;
        scan_exponent(bytes, pos, col, span)?;
    }
    reject_trailing_ident(bytes, *pos, span)?;
    let slice = std::str::from_utf8(&bytes[start..*pos]).map_err(|_| bad_num(span))?;
    parse_decimal_literal(slice, is_float, span)
}

fn is_hex_prefix(bytes: &[u8], pos: usize) -> bool {
    bytes.get(pos) == Some(&b'0') && matches!(bytes.get(pos + 1), Some(b'x' | b'X'))
}

fn scan_hex_number(
    bytes: &[u8],
    pos: &mut usize,
    col: &mut u32,
    span: Span,
) -> Result<NumLit, String> {
    advance(pos, col, HEX_PREFIX_LEN);
    let int_start = *pos;
    consume_digits(bytes, pos, col, u8::is_ascii_hexdigit);
    let int_digits = &bytes[int_start..*pos];
    let mut frac_digits: &[u8] = &[];
    let mut is_float = false;
    if bytes.get(*pos) == Some(&b'.') {
        is_float = true;
        advance(pos, col, 1);
        let frac_start = *pos;
        consume_digits(bytes, pos, col, u8::is_ascii_hexdigit);
        frac_digits = &bytes[frac_start..*pos];
    }
    if int_digits.is_empty() && frac_digits.is_empty() {
        return Err(bad_num(span));
    }
    let exp = if matches!(bytes.get(*pos), Some(b'p' | b'P')) {
        is_float = true;
        scan_exponent(bytes, pos, col, span)?
    } else {
        0
    };
    reject_trailing_ident(bytes, *pos, span)?;
    if !is_float {
        return Ok(parse_hex_int(int_digits));
    }
    Ok(NumLit::Float(eval_hex_float(int_digits, frac_digits, exp)))
}

fn parse_decimal_literal(slice: &str, is_float: bool, span: Span) -> Result<NumLit, String> {
    if !is_float
        && slice.len() <= MAX_DECIMAL_INT_CHARS
        && let Ok(int_val) = slice.parse::<i64>()
    {
        return Ok(NumLit::Int(int_val));
    }
    slice
        .parse::<f64>()
        .map(NumLit::Float)
        .map_err(|_| bad_num(span))
}

fn parse_hex_int(digits: &[u8]) -> NumLit {
    let trimmed = trim_leading_zeros(digits);
    if trimmed.len() <= MAX_HEX_INT_DIGITS {
        let text = std::str::from_utf8(trimmed).unwrap_or("0");
        if let Ok(raw) = u64::from_str_radix(if text.is_empty() { "0" } else { text }, HEX_BASE) {
            return NumLit::Int(raw as i64);
        }
    }
    NumLit::Float(eval_hex_float(digits, &[], 0))
}

fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let first_nz = digits
        .iter()
        .position(|&b| b != b'0')
        .unwrap_or(digits.len());
    &digits[first_nz..]
}

fn eval_hex_float(int_digits: &[u8], frac_digits: &[u8], exp: i32) -> f64 {
    let mut acc = 0.0_f64;
    for &b in int_digits {
        acc = acc * HEX_RADIX + hex_nibble(b) as f64;
    }
    let mut frac_scale = 1.0_f64 / HEX_RADIX;
    for &b in frac_digits {
        acc += (hex_nibble(b) as f64) * frac_scale;
        frac_scale /= HEX_RADIX;
    }
    acc * BIN_EXP_BASE.powi(exp)
}

pub(super) fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + HEX_ALPHA_OFFSET,
        _ => b - b'A' + HEX_ALPHA_OFFSET,
    }
}

fn scan_exponent(bytes: &[u8], pos: &mut usize, col: &mut u32, span: Span) -> Result<i32, String> {
    advance(pos, col, 1);
    let mut sign = 1_i32;
    if bytes.get(*pos) == Some(&b'+') {
        advance(pos, col, 1);
    } else if bytes.get(*pos) == Some(&b'-') {
        sign = -1;
        advance(pos, col, 1);
    }
    let start = *pos;
    consume_digits(bytes, pos, col, u8::is_ascii_digit);
    if *pos == start {
        return Err(bad_num(span));
    }
    let raw = std::str::from_utf8(&bytes[start..*pos]).unwrap_or("0");
    let mag = raw.parse::<i32>().unwrap_or(OVERFLOW_EXPONENT);
    Ok(sign.saturating_mul(mag))
}

fn consume_digits(bytes: &[u8], pos: &mut usize, col: &mut u32, pred: fn(&u8) -> bool) {
    while bytes.get(*pos).is_some_and(pred) {
        advance(pos, col, 1);
    }
}

fn reject_trailing_ident(bytes: &[u8], pos: usize, span: Span) -> Result<(), String> {
    if bytes
        .get(pos)
        .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_')
    {
        return Err(bad_num(span));
    }
    Ok(())
}

fn advance(pos: &mut usize, col: &mut u32, count: usize) {
    *pos += count;
    *col += count as u32;
}

fn bad_num(span: Span) -> String {
    format!("{}:{}: malformed number", span.line, span.col)
}
