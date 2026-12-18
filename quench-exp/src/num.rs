//! Numbers as text, the way Lua 5.4 (and C's printf/strtod under it) writes and reads them.

/// Significant digits of `tostring` on a float (Lua's LUAI_NUMFFORMAT "%.14g").
pub const FLOAT_DIGITS: usize = 14;
/// The fewest exponent digits C prints.
const EXP_DIGITS: usize = 2;
/// %g switches to exponent form below this decimal exponent.
const G_MIN_EXP: i32 = -4;
const HEX_RADIX: u32 = 16;

fn non_finite(x: f64) -> String {
    let s = if x.is_nan() { "nan" } else { "inf" };
    // The canonical NaN is positive, but the NaN arithmetic makes on x86 (0/0) is negative.
    if x.is_nan() || x < 0.0 { format!("-{s}") } else { s.to_string() }
}

/// C's `%.{prec}e` exponent spelled C's way: `e+05`.
fn c_exp(rust: &str, upper: bool) -> String {
    let (m, e) = rust.split_once('e').expect("exponent form");
    let (sign, digits) = e.strip_prefix('-').map_or(("+", e), |d| ("-", d));
    let e = if upper { 'E' } else { 'e' };
    format!("{m}{e}{sign}{digits:0>EXP_DIGITS$}")
}

fn strip_zeros(s: &str) -> &str {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s }
}

/// `%.{prec}e`.
pub fn fmt_e(x: f64, prec: usize, upper: bool) -> String {
    if !x.is_finite() {
        return non_finite(x);
    }
    c_exp(&format!("{x:.prec$e}"), upper)
}

/// `%.{prec}f`.
pub fn fmt_f(x: f64, prec: usize) -> String {
    if !x.is_finite() {
        return non_finite(x);
    }
    format!("{x:.prec$}")
}

/// `%.{prec}g` (`alt`: `%#g`, keeping trailing zeros).
pub fn fmt_g(x: f64, prec: usize, alt: bool, upper: bool) -> String {
    if !x.is_finite() {
        return non_finite(x);
    }
    let p = prec.max(1);
    let e = format!("{x:.*e}", p - 1);
    let exp: i32 = e.split_once('e').expect("exponent form").1.parse().expect("exponent");
    if exp < G_MIN_EXP || exp >= p as i32 {
        let (m, _) = e.split_once('e').expect("exponent form");
        let m = if alt { m } else { strip_zeros(m) };
        return c_exp(&format!("{m}e{exp}"), upper);
    }
    let f = format!("{x:.*}", (p as i32 - 1 - exp) as usize);
    if alt { f } else { strip_zeros(&f).to_string() }
}

/// `tostring` of a float: "%.14g", with ".0" added when that reads as an integer.
pub fn fmt_float(x: f64, out: &mut Vec<u8>) {
    let s = fmt_g(x, FLOAT_DIGITS, false, false);
    let looks_int = s.bytes().all(|c| c == b'-' || c.is_ascii_digit());
    out.extend_from_slice(s.as_bytes());
    if looks_int {
        out.extend_from_slice(b".0");
    }
}

pub fn fmt_int(i: i64, out: &mut Vec<u8>) {
    use std::io::Write;
    write!(out, "{i}").expect("write to a vector");
}

/// A Lua numeral (`tonumber`, string coercion): an integer, or a float when it has a fraction or an
/// exponent or a decimal integer overflows.
pub enum Num {
    Int(i64),
    Float(f64),
}

pub fn parse(s: &[u8]) -> Option<Num> {
    let t = std::str::from_utf8(s).ok()?.trim_matches(|c: char| c.is_ascii_whitespace());
    let (neg, body) = match t.as_bytes().first()? {
        b'-' => (true, &t[1..]),
        b'+' => (false, &t[1..]),
        _ => (false, t),
    };
    if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        return parse_hex(hex, neg);
    }
    if !body.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-')) || body.is_empty() {
        return None;
    }
    if body.bytes().all(|c| c.is_ascii_digit()) {
        if let Ok(u) = body.parse::<u64>() {
            let max = if neg { i64::MIN.unsigned_abs() } else { i64::MAX as u64 };
            if u <= max {
                return Some(Num::Int(if neg { (u as i64).wrapping_neg() } else { u as i64 }));
            }
        }
    }
    let f: f64 = body.parse().ok()?;
    Some(Num::Float(if neg { -f } else { f }))
}

/// Hex integers wrap around (Lua's rule); hex floats are not read.
fn parse_hex(h: &str, neg: bool) -> Option<Num> {
    if h.is_empty() || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let u = h.bytes().fold(0u64, |a, c| a.wrapping_mul(u64::from(HEX_RADIX)).wrapping_add(u64::from((c as char).to_digit(HEX_RADIX).unwrap())));
    Some(Num::Int(if neg { (u as i64).wrapping_neg() } else { u as i64 }))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tostr(x: f64) -> String {
        let mut v = Vec::new();
        fmt_float(x, &mut v);
        String::from_utf8(v).unwrap()
    }

    #[test]
    fn floats_print_like_lua() {
        assert_eq!(tostr(1.0), "1.0");
        assert_eq!(tostr(-0.0), "-0.0");
        assert_eq!(tostr(0.1), "0.1");
        assert_eq!(tostr(1e15), "1e+15");
        assert_eq!(tostr(1e100), "1e+100");
        assert_eq!(tostr(123456789012345.0), "1.2345678901234e+14");
        assert_eq!(tostr(3.14159265358979), "3.1415926535898");
        assert_eq!(tostr(1e-5), "1e-05");
        assert_eq!(tostr(f64::INFINITY), "inf");
        assert_eq!(tostr(f64::NEG_INFINITY), "-inf");
        assert_eq!(fmt_f(5.256, 2), "5.26");
        assert_eq!(fmt_g(100000.0, 6, false, false), "100000");
        assert_eq!(fmt_g(1000000.0, 6, false, false), "1e+06");
        assert_eq!(fmt_e(12345.678, 3, false), "1.235e+04");
    }

    #[test]
    fn numerals_read_like_lua() {
        assert!(matches!(parse(b" 42 "), Some(Num::Int(42))));
        assert!(matches!(parse(b"-0x10"), Some(Num::Int(-16))));
        assert!(matches!(parse(b"1.5e2"), Some(Num::Float(f)) if f == 150.0));
        assert!(matches!(parse(b"9223372036854775808"), Some(Num::Float(_))));
        assert!(matches!(parse(b"-9223372036854775808"), Some(Num::Int(i64::MIN))));
        assert!(parse(b"inf").is_none() && parse(b"nan").is_none() && parse(b"").is_none() && parse(b"1x").is_none());
        assert_eq!(parse_radix(b"ff", 16), Some(255));
    }
}
