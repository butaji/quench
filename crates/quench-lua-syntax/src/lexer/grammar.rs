//! Lua numeral grammar: a finite automaton over bytes, and the value of an accepted numeral.
//! The transition table is plain data, so the runtime's staged text conversion (`tonumber`)
//! runs the same automaton over the same columns.
use super::numbers::{DECIMAL_BASE, HEX_BASE, NumLit, hex_nibble};

pub const START: u64 = 0;
pub const SIGN: u64 = 1;
pub const ZERO: u64 = 2;
pub const INTEGER: u64 = 3;
pub const POINT: u64 = 4;
pub const FRACTION: u64 = 5;
pub const EXP: u64 = 6;
pub const EXP_SIGN: u64 = 7;
pub const POWER: u64 = 8;
pub const PREFIX: u64 = 9;
pub const HEX: u64 = 10;
pub const HEX_POINT: u64 = 11;
pub const HEX_FRACTION: u64 = 12;

/// Four-bit successors: one nibble per state of a column.
const BITS: u64 = 4;
/// The bits one hexadecimal digit carries.
const HEX_DIGIT_BITS: u32 = 4;
const MASK: u64 = (1 << BITS) - 1;
const REJECT: u64 = MASK;
/// The state that ends a token at whitespace, from any complete numeral.
pub const END: u64 = REJECT - 1;

const COMPLETE: &[u64] = &[ZERO, INTEGER, FRACTION, POWER, HEX, HEX_FRACTION, END];

/// Accepting states: the numeral ends in one of these.
pub const ACCEPTING: u64 = accepting_states();

const fn accepting_states() -> u64 {
    let mut accepted = 0;
    let mut i = 0;
    while i < COMPLETE.len() {
        accepted |= 1 << COMPLETE[i];
        i += 1;
    }
    accepted
}

/// Successors of each state, for a byte: `column(&[(from, to)])` leaves every other state rejected.
pub const fn column(edges: &[(u64, u64)]) -> u64 {
    let mut word = u64::MAX;
    let mut at = 0;
    while at < edges.len() {
        let (from, to) = edges[at];
        assert!(from < REJECT && to < REJECT);
        let shift = from * BITS;
        word = (word & !(MASK << shift)) | (to << shift);
        at += 1;
    }
    word
}

const fn digit(first: u64) -> u64 {
    column(&[
        (START, first),
        (SIGN, first),
        (ZERO, INTEGER),
        (INTEGER, INTEGER),
        (POINT, FRACTION),
        (FRACTION, FRACTION),
        (EXP, POWER),
        (EXP_SIGN, POWER),
        (POWER, POWER),
        (PREFIX, HEX),
        (HEX, HEX),
        (HEX_POINT, HEX_FRACTION),
        (HEX_FRACTION, HEX_FRACTION),
    ])
}

const SPACE: u64 = space_column();

const fn space_column() -> u64 {
    let mut edges = [(START, START); COMPLETE.len() + 1];
    let mut i = 0;
    while i < COMPLETE.len() {
        edges[i + 1] = (COMPLETE[i], END);
        i += 1;
    }
    column(&edges)
}

const POLARITY: u64 = column(&[(START, SIGN), (EXP, EXP_SIGN)]);
const RADIX: u64 = column(&[(ZERO, PREFIX)]);
const DOT: u64 = column(&[
    (START, POINT),
    (SIGN, POINT),
    (ZERO, FRACTION),
    (INTEGER, FRACTION),
    (PREFIX, HEX_POINT),
    (HEX, HEX_FRACTION),
]);
const BINARY_EXP: u64 = column(&[(HEX, EXP), (HEX_FRACTION, EXP)]);
const LETTER: u64 = column(&[
    (PREFIX, HEX),
    (HEX, HEX),
    (HEX_POINT, HEX_FRACTION),
    (HEX_FRACTION, HEX_FRACTION),
]);
// E is both the decimal exponent marker and a hexadecimal digit.
const DECIMAL_EXP: u64 = LETTER & column(&[(ZERO, EXP), (INTEGER, EXP), (FRACTION, EXP)]);

/// Ordered byte ranges with their columns; a later range refines an earlier one.
pub const COLUMNS: &[(u8, u8, u64)] = &[
    (b'\t', b'\r', SPACE),
    (b' ', b' ', SPACE),
    (b'+', b'+', POLARITY),
    (b'-', b'-', POLARITY),
    (b'0', b'0', digit(ZERO)),
    (b'1', b'9', digit(INTEGER)),
    (b'.', b'.', DOT),
    (b'x', b'x', RADIX),
    (b'X', b'X', RADIX),
    (b'a', b'f', LETTER),
    (b'A', b'F', LETTER),
    (b'e', b'e', DECIMAL_EXP),
    (b'E', b'E', DECIMAL_EXP),
    (b'p', b'p', BINARY_EXP),
    (b'P', b'P', BINARY_EXP),
];

/// The column of `byte`: the last range that covers it, or rejection.
fn column_of(byte: u8) -> u64 {
    let mut found = u64::MAX;
    for &(low, high, edges) in COLUMNS {
        if (low..=high).contains(&byte) {
            found = edges;
        }
    }
    found
}

/// The length of the numeral at the start of `bytes`, if one is there. The token ends before
/// the first byte the automaton rejects or whitespace, and before a `..`.
fn token_length(bytes: &[u8]) -> Option<usize> {
    let mut state = START;
    let mut len = 0;
    for (i, &byte) in bytes.iter().enumerate() {
        if bytes[i..].starts_with(b"..") {
            break;
        }
        let next = (column_of(byte) >> (state * BITS)) & MASK;
        if next >= END {
            break;
        }
        state = next;
        len = i + 1;
    }
    (ACCEPTING & (1 << state) != 0).then_some(len)
}

/// The numeral at the start of `bytes` and its length, if one is there.
pub(super) fn scan_numeral(bytes: &[u8]) -> Option<(NumLit, usize)> {
    let len = token_length(bytes)?;
    Some((value(&bytes[..len]), len))
}

/// The bytes of the `0x` prefix of a hexadecimal numeral.
const HEX_PREFIX_LEN: usize = 2;

/// The value of a validated numeral: an integer unless it has a fraction or an exponent.
/// Decimal integers that overflow become floats; hexadecimal integers wrap modulo 2^64.
fn value(text: &[u8]) -> NumLit {
    let hex = matches!(text, [b'0', b'x' | b'X', ..]);
    let marker = if hex { b'p' } else { b'e' };
    let float = text.iter().any(|&b| b == b'.' || b.eq_ignore_ascii_case(&marker));
    match (hex, float) {
        (false, false) => decimal_integer(text),
        (true, false) => NumLit::Int(hex_integer(&text[HEX_PREFIX_LEN..]) as i64),
        (false, true) => NumLit::Float(decimal_float(text)),
        (true, true) => NumLit::Float(hex_float(&text[HEX_PREFIX_LEN..])),
    }
}

fn decimal_integer(text: &[u8]) -> NumLit {
    let mut value: i64 = 0;
    for &b in text {
        let digit = i64::from(b - b'0');
        match value.checked_mul(i64::from(DECIMAL_BASE)).and_then(|v| v.checked_add(digit)) {
            Some(v) => value = v,
            None => return NumLit::Float(decimal_float(text)),
        }
    }
    NumLit::Int(value)
}

fn hex_integer(digits: &[u8]) -> u64 {
    digits
        .iter()
        .fold(0, |acc, &b| {
            acc.wrapping_mul(u64::from(HEX_BASE)).wrapping_add(u64::from(hex_nibble(b)))
        })
}

/// The correctly rounded binary64 of a validated decimal numeral.
fn decimal_float(text: &[u8]) -> f64 {
    std::str::from_utf8(text).ok().and_then(|s| s.parse().ok()).unwrap_or(0.0)
}

/// The significant hexadecimal digits of a mantissa, kept to one 64-bit word. Digits beyond
/// them only record a sticky bit and move the binary exponent.
#[derive(Default)]
struct HexMantissa {
    bits: u64,
    significant: u32,
    fraction_digits: i64,
    dropped: i64,
    sticky: bool,
}

const MANTISSA_DIGITS: u32 = 16;

impl HexMantissa {
    fn push(&mut self, digit: u8, fraction: bool) {
        if fraction {
            self.fraction_digits += 1;
        }
        if self.significant == 0 && digit == 0 {
            return;
        }
        if self.significant < MANTISSA_DIGITS {
            self.bits = (self.bits << HEX_DIGIT_BITS) | u64::from(digit);
            self.significant += 1;
        } else {
            self.dropped += 1;
            self.sticky |= digit != 0;
        }
    }

    /// The value of `bits * 2^(exponent - 4 * fraction digits + 4 * dropped digits)`.
    fn value(&self, exponent: i64) -> f64 {
        if self.bits == 0 {
            return 0.0;
        }
        let digit_bits = i64::from(HEX_DIGIT_BITS);
        let exponent = exponent
            .saturating_sub(digit_bits * self.fraction_digits)
            .saturating_add(digit_bits * self.dropped);
        round_binary(self.bits, self.sticky, exponent)
    }
}

/// A validated hexadecimal numeral after its `0x` prefix.
fn hex_float(body: &[u8]) -> f64 {
    let mut mantissa = HexMantissa::default();
    let mut fraction = false;
    let mut at = 0;
    while at < body.len() && !matches!(body[at], b'p' | b'P') {
        if body[at] == b'.' {
            fraction = true;
        } else {
            mantissa.push(hex_nibble(body[at]), fraction);
        }
        at += 1;
    }
    let exponent = body.get(at + 1..).map_or(0, binary_exponent);
    mantissa.value(exponent)
}

/// The decimal binary exponent after `p`, with an optional sign; saturates on overflow.
fn binary_exponent(text: &[u8]) -> i64 {
    let (negative, digits) = match text.first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let magnitude = digits.iter().fold(0i64, |acc, &b| {
        acc.saturating_mul(i64::from(DECIMAL_BASE))
            .saturating_add(i64::from(b - b'0'))
    });
    if negative { -magnitude } else { magnitude }
}

/// Binary64 precision, counting the implicit leading bit.
const MANTISSA_BITS: i64 = 53;
/// The largest unbiased exponent of a finite binary64, which is also its bias.
const EXPONENT_BIAS: i64 = 1023;
/// The exponent of the leading bit of the smallest normal number.
const MIN_NORMAL_EXPONENT: i64 = -1022;
/// The exponent of the unit of the smallest subnormal number.
const MIN_SUBNORMAL_EXPONENT: i64 = -1074;
/// Below this leading-bit exponent, even a value rounds to zero.
const ZERO_ROUNDING_EXPONENT: i64 = -1075;

/// The binary64 nearest to `bits * 2^exponent`, rounding ties to even. `sticky` records nonzero
/// bits below `bits`. Subnormal results keep fewer significant bits.
fn round_binary(bits: u64, sticky: bool, exponent: i64) -> f64 {
    let length = i64::from(u64::BITS - bits.leading_zeros());
    let top = exponent.saturating_add(length - 1);
    if top > EXPONENT_BIAS {
        return f64::INFINITY;
    }
    if top < ZERO_ROUNDING_EXPONENT {
        return 0.0;
    }
    let precision = if top >= MIN_NORMAL_EXPONENT {
        MANTISSA_BITS
    } else {
        MANTISSA_BITS + top - MIN_NORMAL_EXPONENT
    };
    let shift = length - precision;
    let (mantissa, scale) = if shift <= 0 {
        (u128::from(bits) << -shift, exponent + shift)
    } else {
        let m = u128::from(bits);
        let kept = m >> shift;
        let rem = m & ((1 << shift) - 1);
        let half = 1 << (shift - 1);
        let up = rem > half || (rem == half && (sticky || kept & 1 == 1));
        (kept + u128::from(up), exponent + shift)
    };
    mantissa as f64 * power_of_two(scale)
}

/// `2^k` for the exponents a rounded binary64 mantissa can take: `k` in `-1074..=971`.
fn power_of_two(k: i64) -> f64 {
    if k >= MIN_NORMAL_EXPONENT {
        let biased = (k + EXPONENT_BIAS) as u64;
        f64::from_bits(biased << (MANTISSA_BITS - 1))
    } else {
        f64::from_bits(1u64 << (k - MIN_SUBNORMAL_EXPONENT))
    }
}
