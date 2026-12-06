//! ECMAScript's StringToNumber over UTF-8 bytes, correctly rounded, with no allocation: a
//! decimal that fits the exact fast path (Clinger: at most 19 digits, a significand below
//! 2^53 and a power of ten up to 10^22) converts in one operation, and any other decimal
//! through a fixed-size big integer (`Big`).

/// Powers of ten a binary64 holds exactly.
const EXACT_POWERS: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];
/// Significant digits a decimal keeps: past 768 only whether the rest is zero decides a tie,
/// which one sticky digit keeps.
const MOST_DIGITS: usize = 768;
/// 32-bit limbs of `Big`: enough for 10^(343 + 768) shifted past a 66-bit quotient.
const LIMBS: usize = 140;
/// Bits of a binary64 significand, with its hidden bit.
const SIGNIFICAND_BITS: i32 = 53;
/// Bits of a binary64 fraction field: its significand less the hidden bit.
pub(super) const FRACTION_BITS: u32 = 52;
/// The mask of a binary64 fraction field.
pub(super) const FRACTION_MASK: u64 = (1 << FRACTION_BITS) - 1;
/// The all-ones biased exponent that marks infinity.
pub(super) const INFINITE_EXPONENT: u64 = 2047;
/// The exponent bias of binary64: the biased exponent of 2^0.
pub(super) const EXPONENT_BIAS: i32 = 1023;
/// The unbiased exponent of the smallest normal binary64, 2^-1022.
const MIN_EXPONENT: i32 = 1 - EXPONENT_BIAS;
/// Bits of a 64-bit word: the width of the top bits `assemble` rounds from.
const WORD_BITS: i32 = 64;
/// Bits of a `Big` limb.
const LIMB_BITS: i32 = 32;
/// The base of decimal digits.
pub(super) const DECIMAL_BASE: u32 = 10;
/// Decimal digits one `power_of_ten` step multiplies by: 10^9 fits a limb.
const POWER_STEP_DIGITS: u32 = 9;
/// 10^`POWER_STEP_DIGITS`, the factor of one `power_of_ten` step.
const POWER_STEP: u32 = 1_000_000_000;
/// Bits a `slow` quotient keeps past its top word: the 64 rounded bits, a round bit and a sticky bit.
const QUOTIENT_BITS: i32 = 66;
/// Decimal digits a u64 holds: a decimal of at most this many takes the exact fast path.
const EXACT_DIGITS: usize = 19;
/// The decimal exponent past which a value overflows to infinity.
const MAX_DECIMAL_EXPONENT: i64 = 310;
/// The decimal exponent past which a value underflows to zero.
const MIN_DECIMAL_EXPONENT: i64 = -330;
/// The magnitude an exponent part saturates at: past any exponent that decides a value.
const EXPONENT_LIMIT: i64 = 1 << 40;
/// Bytes of a `0x`, `0o` or `0b` prefix.
const PREFIX_BYTES: usize = 2;
/// The radix of a `0x` literal.
const RADIX_HEX: u32 = 16;
/// The radix of a `0o` literal.
const RADIX_OCTAL: u32 = 8;
/// The radix of a `0b` literal.
const RADIX_BINARY: u32 = 2;

/// The Number of `text`, NaN where it is no StringNumericLiteral.
pub(super) fn parse(text: &[u8]) -> f64 {
    let text = trim(text);
    if text.is_empty() {
        return 0.0;
    }
    if let Some(value) = radix_literal(text) {
        return value;
    }
    let (negative, body) = match text.split_first() {
        Some((b'-', rest)) => (true, rest),
        Some((b'+', rest)) => (false, rest),
        _ => (false, text),
    };
    let magnitude = if body == b"Infinity" {
        f64::INFINITY
    } else {
        decimal(body).unwrap_or(f64::NAN)
    };
    if negative {
        -magnitude
    } else {
        magnitude
    }
}

/// The UTF-8 encodings of the white space and line terminators past ASCII that StringToNumber trims.
const WIDE_SPACE: [&[u8]; 18] = [
    b"\xc2\xa0",
    b"\xef\xbb\xbf",
    b"\xe1\x9a\x80",
    b"\xe2\x80\x80",
    b"\xe2\x80\x81",
    b"\xe2\x80\x82",
    b"\xe2\x80\x83",
    b"\xe2\x80\x84",
    b"\xe2\x80\x85",
    b"\xe2\x80\x86",
    b"\xe2\x80\x87",
    b"\xe2\x80\x88",
    b"\xe2\x80\x89",
    b"\xe2\x80\x8a",
    b"\xe2\x80\xa8",
    b"\xe2\x80\xa9",
    b"\xe2\x80\xaf",
    b"\xe2\x81\x9f",
];

/// The length of the white space `text` starts with, if it starts with one.
fn space_at(text: &[u8], end: bool) -> usize {
    let ascii = |byte: u8| matches!(byte, b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ');
    let edge = if end { text.last() } else { text.first() };
    if edge.is_some_and(|&byte| ascii(byte)) {
        return 1;
    }
    let ideographic: &[u8] = b"\xe3\x80\x80";
    WIDE_SPACE
        .iter()
        .copied()
        .chain(core::iter::once(ideographic))
        .find(|space| {
            if end {
                text.ends_with(space)
            } else {
                text.starts_with(space)
            }
        })
        .map_or(0, <[u8]>::len)
}

fn trim(mut text: &[u8]) -> &[u8] {
    while let length @ 1.. = space_at(text, false) {
        text = text.get(length..).unwrap_or_default();
    }
    while let length @ 1.. = space_at(text, true) {
        text = text.get(..text.len() - length).unwrap_or_default();
    }
    text
}

/// A `0x`, `0o` or `0b` literal's value: exact to 128 bits, then rounded once, its dropped
/// bits kept as a sticky bit. `None` for no such prefix.
fn radix_literal(text: &[u8]) -> Option<f64> {
    let radix: u32 = match text.get(..PREFIX_BYTES)? {
        b"0x" | b"0X" => RADIX_HEX,
        b"0o" | b"0O" => RADIX_OCTAL,
        b"0b" | b"0B" => RADIX_BINARY,
        _ => return None,
    };
    let digits = text.get(PREFIX_BYTES..)?;
    let shift = radix.trailing_zeros();
    let (mut value, mut dropped) = (0u128, 0i32);
    for &byte in digits {
        let Some(digit) = (byte as char).to_digit(radix) else {
            return Some(f64::NAN);
        };
        if value >> (u128::BITS - shift) != 0 {
            // Full: the digit only scales the value, and a nonzero one sets the sticky bit.
            value |= u128::from(digit != 0);
            dropped += shift as i32;
        } else {
            value = (value << shift) | u128::from(digit);
        }
    }
    if digits.is_empty() {
        return Some(f64::NAN);
    }
    if value == 0 {
        return Some(0.0);
    }
    // The top 64 bits, from the value's highest set bit, and whether any bit below them is set.
    let (word, lead) = (WORD_BITS, value.leading_zeros() as i32);
    let normalized = value << lead;
    Some(assemble(
        (normalized >> word) as u64,
        normalized as u64 != 0,
        word - lead + dropped,
    ))
}

/// The significant digits of a decimal and the power of ten that scales them.
struct Digits {
    digits: [u8; MOST_DIGITS + 1],
    count: usize,
    exponent: i64,
}

/// A StrUnsignedDecimalLiteral's value, `None` for any other text.
pub(super) fn decimal(text: &[u8]) -> Option<f64> {
    let mut parsed = Digits {
        digits: [0; MOST_DIGITS + 1],
        count: 0,
        exponent: 0,
    };
    let (mut at, mut seen) = (0, false);
    let take = |byte: u8, fraction: bool, parsed: &mut Digits| {
        if parsed.count == 0 && byte == b'0' {
            parsed.exponent -= i64::from(fraction);
        } else if parsed.count < MOST_DIGITS {
            parsed.digits[parsed.count] = byte - b'0';
            parsed.count += 1;
            parsed.exponent -= i64::from(fraction);
        } else {
            // A sticky digit stands for every nonzero digit past the kept ones.
            parsed.digits[MOST_DIGITS] |= u8::from(byte != b'0');
            parsed.exponent += i64::from(!fraction);
        }
    };
    while let Some(&byte) = text.get(at).filter(|byte| byte.is_ascii_digit()) {
        take(byte, false, &mut parsed);
        (at, seen) = (at + 1, true);
    }
    if text.get(at) == Some(&b'.') {
        at += 1;
        while let Some(&byte) = text.get(at).filter(|byte| byte.is_ascii_digit()) {
            take(byte, true, &mut parsed);
            (at, seen) = (at + 1, true);
        }
    }
    if !seen {
        return None;
    }
    at += exponent_part(text.get(at..)?, &mut parsed.exponent)?;
    (at == text.len()).then(|| digits_value(&mut parsed))
}

/// The length of an `e` exponent part at the start of `text`, added to `exponent`; 0 for none,
/// `None` for a malformed one.
fn exponent_part(text: &[u8], exponent: &mut i64) -> Option<usize> {
    if !matches!(text.first(), Some(b'e' | b'E')) {
        return Some(0);
    }
    // A sign, if any, sits between the `e` and the digits.
    let (negative, sign) = match text.get(1) {
        Some(b'-') => (true, 1),
        Some(b'+') => (false, 1),
        _ => (false, 0),
    };
    let start = 1 + sign;
    let mut at = start;
    let mut value: i64 = 0;
    while let Some(&byte) = text.get(at).filter(|byte| byte.is_ascii_digit()) {
        value = (value * i64::from(DECIMAL_BASE) + i64::from(byte - b'0')).min(EXPONENT_LIMIT);
        at += 1;
    }
    *exponent += if negative { -value } else { value };
    (at > start).then_some(at)
}

/// The correctly rounded value of `parsed`.
/// The value of the digits when they and the exponent are exact in `f64`: the significand scaled
/// by an exact power of ten, `None` otherwise.
fn exact_digits_value(parsed: &Digits) -> Option<f64> {
    let significand = parsed
        .digits
        .iter()
        .take(parsed.count)
        .fold(0u64, |value, &digit| {
            value * u64::from(DECIMAL_BASE) + u64::from(digit)
        });
    let power = usize::try_from(parsed.exponent.unsigned_abs())
        .ok()
        .and_then(|at| EXACT_POWERS.get(at));
    let &power = power.filter(|_| significand < 1 << SIGNIFICAND_BITS)?;
    Some(if parsed.exponent < 0 {
        significand as f64 / power
    } else {
        significand as f64 * power
    })
}

fn digits_value(parsed: &mut Digits) -> f64 {
    if parsed.count == 0 {
        return 0.0;
    }
    let sticky = parsed.digits[MOST_DIGITS] != 0;
    if parsed.count <= EXACT_DIGITS && !sticky {
        if let Some(value) = exact_digits_value(parsed) {
            return value;
        }
    }
    if let Some(digit) = parsed.digits.get_mut(parsed.count).filter(|_| sticky) {
        *digit = 1;
        parsed.count += 1;
        parsed.exponent -= 1;
    }
    let decimal_exponent = parsed.count as i64 + parsed.exponent;
    if decimal_exponent > MAX_DECIMAL_EXPONENT {
        return f64::INFINITY;
    }
    if decimal_exponent < MIN_DECIMAL_EXPONENT {
        return 0.0;
    }
    slow(
        parsed.digits.get(..parsed.count).unwrap_or_default(),
        parsed.exponent as i32,
    )
}

/// A fixed-size unsigned big integer, little-endian 32-bit limbs.
#[derive(Clone, Copy)]
struct Big {
    limbs: [u32; LIMBS],
}

impl Big {
    const ZERO: Self = Self { limbs: [0; LIMBS] };

    fn multiply_add(&mut self, factor: u32, addend: u32) {
        let mut carry = u64::from(addend);
        for limb in &mut self.limbs {
            let product = u64::from(*limb) * u64::from(factor) + carry;
            *limb = product as u32;
            carry = product >> LIMB_BITS;
        }
    }

    fn bits(&self) -> i32 {
        self.limbs
            .iter()
            .enumerate()
            .rev()
            .find(|(_, limb)| **limb != 0)
            .map_or(0, |(top, limb)| {
                top as i32 * LIMB_BITS + LIMB_BITS - limb.leading_zeros() as i32
            })
    }

    fn bit(&self, at: i32) -> bool {
        at >= 0
            && self
                .limbs
                .get((at / LIMB_BITS) as usize)
                .is_some_and(|limb| limb >> (at % LIMB_BITS) & 1 != 0)
    }

    fn shifted_left(&self, by: i32) -> Self {
        let (words, bits) = ((by / LIMB_BITS) as usize, by % LIMB_BITS);
        let mut out = Self::ZERO;
        for (at, limb) in out.limbs.iter_mut().enumerate().skip(words) {
            let low = self.limbs.get(at - words).copied().unwrap_or_default();
            let below = if bits > 0 && at > words {
                self.limbs
                    .get(at - words - 1)
                    .map_or(0, |limb| limb >> (LIMB_BITS - bits))
            } else {
                0
            };
            *limb = (low << bits) | below;
        }
        out
    }

    fn at_least(&self, other: &Self) -> bool {
        for (mine, theirs) in self.limbs.iter().rev().zip(other.limbs.iter().rev()) {
            if mine != theirs {
                return mine > theirs;
            }
        }
        true
    }

    fn subtract(&mut self, other: &Self) {
        let mut borrow = 0i64;
        for (mine, theirs) in self.limbs.iter_mut().zip(&other.limbs) {
            let difference = i64::from(*mine) - i64::from(*theirs) - borrow;
            *mine = difference as u32;
            borrow = i64::from(difference < 0);
        }
    }

    fn is_zero(&self) -> bool {
        self.limbs.iter().all(|&limb| limb == 0)
    }

    fn power_of_ten(mut exponent: u32) -> Self {
        let mut value = Self::ZERO;
        value.limbs[0] = 1;
        while exponent >= POWER_STEP_DIGITS {
            value.multiply_add(POWER_STEP, 0);
            exponent -= POWER_STEP_DIGITS;
        }
        value.multiply_add(DECIMAL_BASE.pow(exponent), 0);
        value
    }
}

/// `digits` times 10^`exponent`, through `Big`: the top bits of the exact value or quotient
/// and whether any bit below them is set.
fn slow(digits: &[u8], exponent: i32) -> f64 {
    let mut value = Big::ZERO;
    for &digit in digits {
        value.multiply_add(DECIMAL_BASE, u32::from(digit));
    }
    if exponent >= 0 {
        let mut scaled = value;
        for _ in 0..exponent {
            scaled.multiply_add(DECIMAL_BASE, 0);
        }
        let top = scaled.bits();
        let (bits, sticky) = top_bits(&scaled, top);
        return assemble(bits, sticky, top - WORD_BITS);
    }
    let divisor = Big::power_of_ten(exponent.unsigned_abs());
    let shift = (QUOTIENT_BITS + divisor.bits() - value.bits()).max(0);
    let mut remainder = value.shifted_left(shift);
    let mut quotient = Big::ZERO;
    let quotient_bits = remainder.bits() - divisor.bits() + 1;
    for at in (0..quotient_bits.max(0)).rev() {
        let part = divisor.shifted_left(at);
        if remainder.at_least(&part) {
            remainder.subtract(&part);
            if let Some(limb) = quotient.limbs.get_mut((at / LIMB_BITS) as usize) {
                *limb |= 1 << (at % LIMB_BITS);
            }
        }
    }
    let top = quotient.bits();
    let (bits, sticky) = top_bits(&quotient, top);
    assemble(
        bits,
        sticky || !remainder.is_zero(),
        top - WORD_BITS - shift,
    )
}

/// The 64 bits of `value` below its bit `top` (its length), and whether any lower bit is set.
fn top_bits(value: &Big, top: i32) -> (u64, bool) {
    let bits = (0..WORD_BITS).fold(0u64, |bits, at| {
        (bits << 1) | u64::from(value.bit(top - 1 - at))
    });
    let sticky = (0..(top - WORD_BITS).max(0)).any(|at| value.bit(at));
    (bits, sticky)
}

/// The binary64 nearest `bits` × 2^`exponent` (`bits` with its top bit set; `sticky` for a
/// nonzero remainder below), rounding half to even once, at the precision its exponent leaves.
fn assemble(bits: u64, sticky: bool, exponent: i32) -> f64 {
    // The value's binary exponent, and the significand bits a normal or subnormal result keeps.
    let unbiased = exponent + WORD_BITS - 1;
    if unbiased > EXPONENT_BIAS {
        return f64::INFINITY;
    }
    // Below the normal range a result keeps fewer bits, none at all far below it.
    let kept = SIGNIFICAND_BITS - (MIN_EXPONENT - unbiased).max(0);
    let significand = round_to(bits, sticky, WORD_BITS - kept);
    if kept < SIGNIFICAND_BITS {
        // Subnormal: no hidden bit, unless rounding carried into it.
        let biased = significand >> FRACTION_BITS;
        return f64::from_bits(significand & FRACTION_MASK | biased << FRACTION_BITS);
    }
    pack(significand, (unbiased + EXPONENT_BIAS).max(0) as u64)
}

/// The significand `bits` keeps once its lowest `drop` bits are rounded half to even; `sticky`
/// says a nonzero bit lies below `bits`.
fn round_to(bits: u64, sticky: bool, drop: i32) -> u64 {
    let (kept, half, below) = if drop < WORD_BITS {
        (
            bits >> drop,
            bits >> (drop - 1) & 1 != 0,
            sticky || bits & ((1u64 << (drop - 1)) - 1) != 0,
        )
    } else {
        // Every bit is dropped: the top one is the half bit, and the rest lie below it.
        (
            0,
            drop == WORD_BITS && bits >> (WORD_BITS - 1) != 0,
            sticky || drop > WORD_BITS || bits << 1 != 0,
        )
    };
    kept + u64::from(half && (below || kept & 1 != 0))
}

/// The binary64 of a normal `significand` at the biased exponent `biased`, carrying a
/// rounded-up significand into the exponent.
fn pack(mut significand: u64, mut biased: u64) -> f64 {
    if significand >> SIGNIFICAND_BITS != 0 {
        significand >>= 1;
        biased += 1;
    }
    if biased >= INFINITE_EXPONENT {
        return f64::INFINITY;
    }
    f64::from_bits(biased << FRACTION_BITS | (significand & FRACTION_MASK))
}
