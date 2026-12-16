//! The radix numerals both grammars read, rounded by `number_text`'s `assemble`: ECMAScript's `0x`, `0o` and `0b`
//! integers, and Lua's `0x` numerals, whose integers wrap modulo 2^64 and whose fractions take a binary `p` exponent.
//! A value is exact to 128 bits, then rounded once.
use super::number_text::{Grammar, WORD_BITS, assemble, exponent_part};

/// The radix of a `0x` literal.
const RADIX_HEX: u32 = 16;
/// The radix of a `0o` literal.
const RADIX_OCTAL: u32 = 8;
/// The radix of a `0b` literal.
const RADIX_BINARY: u32 = 2;
/// The binary exponent past which a result is infinite or zero, whatever the digits.
const EXPONENT_CAP: i64 = 1 << 30;

/// A radix numeral's digits, scanned in order.
struct Scan {
    /// The leading digits: exact while the value has room for another digit, and past that a digit only sets the
    /// lowest bit, as a sticky bit.
    value: u128,
    /// The binary exponent of the value's lowest bit.
    exponent: i64,
    /// The digits, modulo 2^64.
    wrapped: u64,
}

/// Scans `whole` then `fraction` as digits of `radix`, a fraction digit taking its `radix`'s bits below the value.
/// `None` where one is no digit of `radix`, or where there are none.
fn scan(whole: &[u8], fraction: &[u8], radix: u32) -> Option<Scan> {
    let shift = radix.trailing_zeros();
    let (mut value, mut exponent, mut wrapped) = (0u128, 0i64, 0u64);
    for &byte in whole.iter().chain(fraction) {
        let digit = (byte as char).to_digit(radix)?;
        wrapped = wrapped.wrapping_mul(u64::from(radix)).wrapping_add(u64::from(digit));
        if value >> (u128::BITS - shift) != 0 {
            // Full: the digit only scales the value, and a nonzero one sets the sticky bit.
            value |= u128::from(digit != 0);
            exponent += i64::from(shift);
        } else {
            value = (value << shift) | u128::from(digit);
        }
    }
    let digits = whole.len() + fraction.len();
    let fraction_shift = i64::from(shift) * fraction.len() as i64;
    (digits > 0).then_some(Scan {
        value,
        exponent: exponent - fraction_shift,
        wrapped,
    })
}

/// The binary exponent `rest` is: a `p` marker, an optional sign and decimal digits, and nothing more.
fn binary_exponent(rest: &[u8]) -> Option<i64> {
    let mut exponent = 0;
    (exponent_part(rest, b"pP", &mut exponent)? == rest.len()).then_some(exponent)
}

/// The value of the radix numeral `body`, its sign already split off, `None` where it is none. Under Lua's grammar an
/// integer wraps, and a point or a `p` exponent makes a float.
pub(super) fn radix_literal(body: &[u8], grammar: Grammar) -> Option<f64> {
    let (radix, digits) = match body {
        [b'0', b'x' | b'X', digits @ ..] => (RADIX_HEX, digits),
        [b'0', b'o' | b'O', digits @ ..] if !grammar.lua_hex => (RADIX_OCTAL, digits),
        [b'0', b'b' | b'B', digits @ ..] if !grammar.lua_hex => (RADIX_BINARY, digits),
        _ => return None,
    };
    let marker = digits
        .iter()
        .position(|&byte| grammar.lua_hex && matches!(byte, b'p' | b'P'));
    let (mantissa, binary) = match marker.and_then(|at| digits.split_at_checked(at)) {
        Some((mantissa, rest)) => (mantissa, binary_exponent(rest)?),
        None => (digits, 0),
    };
    let point = mantissa
        .iter()
        .position(|&byte| byte == b'.')
        .filter(|_| grammar.lua_hex)
        .and_then(|at| mantissa.split_at_checked(at))
        .map(|(whole, rest)| (whole, rest.get(1..).unwrap_or_default()));
    let (whole, fraction) = point.unwrap_or((mantissa, Default::default()));
    let scanned = scan(whole, fraction, radix)?;
    if grammar.lua_hex && point.is_none() && marker.is_none() {
        return Some(scanned.wrapped as i64 as f64);
    }
    if scanned.value == 0 {
        return Some(0.0);
    }
    let exponent = (scanned.exponent + binary).clamp(-EXPONENT_CAP, EXPONENT_CAP) as i32;
    // The top 64 bits, from the value's highest set bit, and whether any bit below them is set.
    let lead = scanned.value.leading_zeros() as i32;
    let normalized = scanned.value << lead;
    Some(assemble(
        (normalized >> WORD_BITS) as u64,
        normalized as u64 != 0,
        WORD_BITS - lead + exponent,
    ))
}
