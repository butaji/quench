//! Numbers as text, as Lua 5.4 (and C's printf and strtod under it) writes and reads them: the
//! numerals of the lexer and of `tonumber`, `tostring`, and the printf conversions of
//! `string.format` (in `spec`). The one home for each.

mod spec;
#[cfg(test)]
mod tests;

pub use spec::{Spec, float, integer};

/// `tostring` prints a float with `%.14g` (`LUAI_NUMFFORMAT`).
/// 2^63 as a float: the integers are [-2^63, 2^63).
pub const TWO_63: f64 = 9_223_372_036_854_775_808.0;
pub const FLOAT_DIGITS: usize = 14;
const DECIMAL_RADIX: u64 = 10;
const HEX_RADIX: u64 = 16;
const HEX_DIGIT_BITS: i32 = HEX_RADIX.trailing_zeros() as i32;
/// `lua_strx2number` reads at most this many significant hex digits; the rest only scale.
const HEX_SIGNIFICANT_DIGITS: u32 = 30;
/// An exponent past any finite double: larger ones saturate instead of overflowing `i32`.
const EXPONENT_SATURATION: i32 = 1 << 20;
/// A power-of-two step that stays normal: `ldexp` scales by it until the rest is in range.
const LDEXP_STEP: i32 = 1000;
const F64_EXPONENT_BIAS: i32 = 1023;
const F64_MANTISSA_BITS: u32 = 52;

/// A Lua number: an integer or a float.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Int(i64),
    Float(f64),
}

/// `tostring` of a float, appended to `out`: `%.14g`, plus ".0" when that reads as an integer.
pub fn fmt_float(x: f64, out: &mut Vec<u8>) {
    let spec = Spec { precision: Some(FLOAT_DIGITS), ..Spec::default() };
    let s = float(x, b'g', &spec);
    let looks_int = s.iter().all(|c| matches!(c, b'-' | b'0'..=b'9'));
    out.extend_from_slice(&s);
    if looks_int {
        out.extend_from_slice(b".0");
    }
}

/// `tostring` of an integer, appended to `out`.
pub fn fmt_int(i: i64, out: &mut Vec<u8>) {
    out.extend_from_slice(&integer(i, b'd', &Spec::default()));
}

/// `tonumber` on a string, and a lexer's numeral: surrounding Lua whitespace and one sign are
/// allowed; `inf` and `nan` are not numbers. A numeral is an integer when it reads as one (hex
/// integers wrap modulo 2^64, decimal ones that overflow are floats), else a float (decimal through
/// the correctly rounded parse, as `strtod`; hex as `lua_strx2number`).
pub fn parse(s: &[u8]) -> Option<Num> {
    let s = trim_space(s);
    if s.iter().any(|&c| c == b'n' || c == b'N') {
        return None;
    }
    let (negative, body) = match s {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, s),
    };
    if matches!(body.first(), Some(b'+' | b'-')) {
        return None;
    }
    if let Some(i) = decimal_int(body, negative) {
        return Some(Num::Int(i));
    }
    let n = numeral(body)?;
    Some(match (negative, n) {
        (false, n) => n,
        (true, Num::Int(i)) => Num::Int(i.wrapping_neg()),
        (true, Num::Float(f)) => Num::Float(-f),
    })
}

/// C's `isspace` in the C locale.
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

fn trim_space(s: &[u8]) -> &[u8] {
    let start = s.iter().position(|&c| !is_space(c)).unwrap_or(s.len());
    let end = s.iter().rposition(|&c| !is_space(c)).map_or(start, |i| i + 1);
    &s[start..end]
}

fn numeral(s: &[u8]) -> Option<Num> {
    match s {
        [b'0', b'x' | b'X', hex @ ..] => match hex_int(hex) {
            Some(i) => Some(Num::Int(i)),
            None => hex_float(hex).map(Num::Float),
        },
        _ => std::str::from_utf8(s).ok()?.parse().ok().map(Num::Float),
    }
}

fn digit(c: u8, radix: u64) -> Option<u64> {
    (c as char).to_digit(radix as u32).map(u64::from)
}

fn hex_int(h: &[u8]) -> Option<i64> {
    if h.is_empty() {
        return None;
    }
    h.iter()
        .try_fold(0u64, |a, &c| Some(a.wrapping_mul(HEX_RADIX).wrapping_add(digit(c, HEX_RADIX)?)))
        .map(|a| a as i64)
}

/// A decimal integer that fits: a negative one may reach `i64::MIN` (Lua's `l_str2int` allows the
/// extra digit under a minus sign). Past that the numeral is a float.
fn decimal_int(s: &[u8], negative: bool) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    let magnitude = s.iter().try_fold(0u64, |a, &c| a.checked_mul(DECIMAL_RADIX)?.checked_add(digit(c, DECIMAL_RADIX)?))?;
    let limit = i64::MAX as u64 + u64::from(negative);
    (magnitude <= limit).then(|| if negative { (magnitude as i64).wrapping_neg() } else { magnitude as i64 })
}

/// `lua_strx2number` on the text after `0x`: hex digits with an optional point, then an optional
/// binary exponent `p[+-]ddd`.
fn hex_float(h: &[u8]) -> Option<f64> {
    let (mut r, mut e, mut sig, mut any, mut dot) = (0.0f64, 0i32, 0u32, false, false);
    let mut i = 0;
    while let Some(&c) = h.get(i) {
        if c == b'.' && !dot {
            dot = true;
        } else if let Some(d) = digit(c, HEX_RADIX) {
            any = true;
            if sig > 0 || d != 0 {
                sig += 1;
                if sig <= HEX_SIGNIFICANT_DIGITS {
                    r = r * HEX_RADIX as f64 + d as f64
                } else {
                    e += 1
                }
            }
            e -= i32::from(dot);
        } else {
            break;
        }
        i += 1;
    }
    if !any {
        return None;
    }
    e = e.saturating_mul(HEX_DIGIT_BITS);
    if i < h.len() {
        e = e.saturating_add(binary_exponent(&h[i..])?);
    }
    Some(ldexp(r, e))
}

/// `p[+-]digits` to the end of the numeral.
fn binary_exponent(s: &[u8]) -> Option<i32> {
    let (sign, digits) = match s {
        [b'p' | b'P', b'-', d @ ..] => (-1, d),
        [b'p' | b'P', b'+', d @ ..] | [b'p' | b'P', d @ ..] => (1, d),
        _ => return None,
    };
    if digits.is_empty() {
        return None;
    }
    let n = digits.iter().try_fold(0i32, |a, &c| {
        Some((a * DECIMAL_RADIX as i32 + digit(c, DECIMAL_RADIX)? as i32).min(EXPONENT_SATURATION))
    })?;
    Some(sign * n)
}

fn pow2(k: i32) -> f64 {
    f64::from_bits(((k + F64_EXPONENT_BIAS) as u64) << F64_MANTISSA_BITS)
}

fn ldexp(mut r: f64, mut e: i32) -> f64 {
    while e > LDEXP_STEP {
        r *= pow2(LDEXP_STEP);
        e -= LDEXP_STEP;
    }
    while e < -LDEXP_STEP {
        r *= pow2(-LDEXP_STEP);
        e += LDEXP_STEP;
    }
    r * pow2(e)
}

/// `tonumber(s, base)`: an integer in `base` (2..=36), wrapping.
pub fn parse_radix(s: &[u8], base: u32) -> Option<i64> {
    let t = std::str::from_utf8(s).ok()?.trim_matches(|c: char| c.is_ascii_whitespace());
    let (neg, body) = t.strip_prefix('-').map_or((false, t), |b| (true, b));
    if body.is_empty() {
        return None;
    }
    let mut n = 0i64;
    for c in body.chars() {
        n = n.wrapping_mul(i64::from(base)).wrapping_add(i64::from(c.to_digit(base)?));
    }
    Some(if neg { n.wrapping_neg() } else { n })
}

/// `%.{prec}e`, `%.{prec}f` and `%.{prec}g` of `x` as text.
pub fn fmt_e(x: f64, prec: usize, upper: bool) -> String {
    lossless(float(x, if upper { b'E' } else { b'e' }, &precision(prec)))
}
pub fn fmt_f(x: f64, prec: usize) -> String {
    lossless(float(x, b'f', &precision(prec)))
}
pub fn fmt_g(x: f64, prec: usize, alt: bool, upper: bool) -> String {
    let spec = Spec { hash: alt, ..precision(prec) };
    lossless(float(x, if upper { b'G' } else { b'g' }, &spec))
}

fn precision(prec: usize) -> Spec {
    Spec { precision: Some(prec), ..Spec::default() }
}

/// Printf output is ASCII.
fn lossless(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("printf output is ASCII")
}
