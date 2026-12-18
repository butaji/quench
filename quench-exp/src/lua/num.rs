//! Numerals to numbers, as Lua 5.4's `luaO_str2num`: an integer when the text reads as one (hex
//! integers wrap modulo 2^64, decimal ones that overflow fall through to float), else a float
//! (decimal through Rust's correctly rounded parse, as `strtod`; hex as `lua_strx2number`).

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Int(i64),
    Float(f64),
}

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

pub fn convert(s: &[u8]) -> Option<Num> {
    match hex_body(s) {
        Some(h) => match hex_int(h) {
            Some(i) => Some(Num::Int(i)),
            None => hex_float(h).map(Num::Float),
        },
        None => match decimal_int(s) {
            Some(i) => Some(Num::Int(i)),
            None => std::str::from_utf8(s).ok()?.parse().ok().map(Num::Float),
        },
    }
}

fn hex_body(s: &[u8]) -> Option<&[u8]> {
    match s {
        [b'0', b'x' | b'X', rest @ ..] => Some(rest),
        _ => None,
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
        .try_fold(0u64, |a, &c| {
            Some(a.wrapping_mul(HEX_RADIX).wrapping_add(digit(c, HEX_RADIX)?))
        })
        .map(|a| a as i64)
}

fn decimal_int(s: &[u8]) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    s.iter().try_fold(0i64, |a, &c| {
        a.checked_mul(DECIMAL_RADIX as i64)?
            .checked_add(digit(c, DECIMAL_RADIX)? as i64)
    })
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
