//! `Number::toString(number, radix)` of a finite Number in a radix of 2..=36 (ECMA-262 6.1.6.1.20): V8's
//! `DoubleToRadixCString`, which Node's output follows, written on the stack. Core alone, so a residual image's edge
//! rows run this same file (`aot::replay_support`).

/// The radix of `Number.prototype.toString` with no argument, and of its decimal text.
pub(crate) const DECIMAL_RADIX: i32 = 10;

/// Half of a unit: the rounding point of a fraction, and half the gap to the next double.
const HALF_FRACTION: f64 = 0.5;

/// The digits `Number.prototype.toString(radix)` spells, after their sign.
const RADIX_DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// The most binary integer digits a finite double spells: its integer part is below 2^MAX_EXP,
/// with one more for a quotient that the division rounds up.
const RADIX_INTEGER_DIGITS: usize = f64::MAX_EXP as usize + 1;
/// The most fraction digits a radix in 2..=36 spells: from the point down to the least
/// subnormal, 2^-1074, which is 1074 binary digits, with one more for the rounding of each
/// scaled digit.
const RADIX_FRACTION_DIGITS: usize = (1 - f64::MIN_EXP) as usize + f64::MANTISSA_DIGITS as usize;
/// The index of the point in a radix text's buffer: after the byte for its sign and the
/// integer digits.
const RADIX_POINT: usize = 1 + RADIX_INTEGER_DIGITS;
/// A radix text on the stack: its sign, integer digits, point and fraction digits.
const RADIX_TEXT_CAPACITY: usize = RADIX_POINT + 1 + RADIX_FRACTION_DIGITS;

/// `Number::toString(number, radix)` of a finite `number` and a radix in 2..=36, written into
/// `buffer` and answered as its slice: V8's `DoubleToRadixCString`, which Node's output
/// follows. Integer digits are written from the point backwards, fraction digits forwards from
/// it, so the text needs no growing storage. An integer below 2^53 has no fraction and no digit
/// below the double's precision, so it is only its integer digits.
fn radix_text(number: f64, radix: u32, buffer: &mut [u8; RADIX_TEXT_CAPACITY]) -> &[u8] {
    let value = number.abs();
    let mut integer = whole_part(value);
    let fraction = value - integer;
    // Half the distance to the next double, at least the least positive one.
    let delta = (HALF_FRACTION * (next_double(value) - value)).max(next_double(0.0));
    let (fraction_len, carried) = write_fraction_digits(
        fraction,
        delta,
        radix,
        buffer.get_mut(RADIX_POINT + 1..).unwrap_or_default(),
    );
    if carried {
        integer += 1.0;
    }
    let mut start = write_integer_digits(
        integer,
        radix,
        buffer.get_mut(..RADIX_POINT).unwrap_or_default(),
    );
    if number < 0.0 {
        start = start.saturating_sub(1);
        put(buffer, start, b'-');
    }
    let end = finish_fraction(buffer, fraction_len);
    buffer.get(start..end).unwrap_or_default()
}

/// Writes the fraction digits of `fraction` (in [0, 1)) into `digits`, as their values, from the
/// point down. A digit is written while the fraction still exceeds `delta`, the half gap to the
/// next double, which scales with each digit. Answers the digit count, and whether a round-up
/// carried through every digit into the integer part.
fn write_fraction_digits(
    mut fraction: f64,
    mut delta: f64,
    radix: u32,
    digits: &mut [u8],
) -> (usize, bool) {
    let base = f64::from(radix);
    if fraction < delta {
        return (0, false);
    }
    let mut length = 0;
    loop {
        fraction *= base;
        delta *= base;
        let digit = fraction as usize;
        if length >= digits.len() {
            return (length, false);
        }
        put(digits, length, digit as u8);
        length += 1;
        fraction -= digit as f64;
        let rounds_up = fraction > HALF_FRACTION || (fraction == HALF_FRACTION && digit & 1 == 1);
        if rounds_up && fraction + delta > 1.0 {
            return round_up_digits(&mut digits[..length], radix);
        }
        if fraction < delta {
            return (length, false);
        }
    }
}

/// Rounds the fraction digit values `digits` up one place: the last digit below the radix's last
/// value is incremented, and each digit at that last value is dropped. Answers the digits kept,
/// and whether every digit was dropped, which carries into the integer part.
fn round_up_digits(digits: &mut [u8], radix: u32) -> (usize, bool) {
    let mut length = digits.len();
    while length > 0 {
        length -= 1;
        let Some(slot) = digits.get_mut(length) else {
            break;
        };
        if u32::from(*slot) + 1 < radix {
            *slot += 1;
            return (length + 1, false);
        }
    }
    (0, true)
}

/// Writes the radix digits of the whole number `integer` ending at the end of `digits`, with
/// the zeros that the double's precision leaves at its end, and answers where they start.
fn write_integer_digits(mut integer: f64, radix: u32, digits: &mut [u8]) -> usize {
    let base = f64::from(radix);
    let mut start = digits.len();
    // Digits below the double's precision are zeros.
    while binary_exponent(integer / base) > 0 && start > 0 {
        integer /= base;
        start -= 1;
        put(digits, start, b'0');
    }
    while start > 0 {
        // Below `base * 2^53` (the loop above) the whole `integer` is an exact u64, whose remainder is the binary64's.
        let remainder = (integer as u64) % nonzero(radix);
        start -= 1;
        put(digits, start, digit(remainder));
        integer = (integer - remainder as f64) / base;
        if integer <= 0.0 {
            break;
        }
    }
    start
}

/// Spells the `count` fraction digit values after the point, and writes the point before them
/// when there are any. Answers the end of the text.
fn finish_fraction(buffer: &mut [u8; RADIX_TEXT_CAPACITY], count: usize) -> usize {
    if count == 0 {
        return RADIX_POINT;
    }
    put(buffer, RADIX_POINT, b'.');
    let end = RADIX_POINT + 1 + count;
    for slot in buffer.get_mut(RADIX_POINT + 1..end).unwrap_or_default() {
        *slot = digit(u64::from(*slot));
    }
    end
}

/// 2^53: integers of smaller magnitude are exact doubles.
const EXACT_INTEGER_LIMIT: f64 = (1_u64 << f64::MANTISSA_DIGITS) as f64;

/// The most units an exact integer below 2^53 takes in any radix: 53 binary digits and a sign.
const INTEGER_RADIX_CAPACITY: usize = f64::MANTISSA_DIGITS as usize + 1;

/// Hands `use_text` the radix-`radix` text of the finite `number`, written on the stack: an exact
/// integer into a buffer of `INTEGER_RADIX_CAPACITY`, any other number into the full
/// `RADIX_TEXT_CAPACITY` buffer, so the common integer call clears no large buffer.
pub(crate) fn with_radix_text<T>(number: f64, radix: u32, use_text: impl FnOnce(&[u8]) -> T) -> T {
    let exact = number.abs() < EXACT_INTEGER_LIMIT && whole_part(number.abs()) == number.abs();
    if exact {
        let mut buffer = [0u8; INTEGER_RADIX_CAPACITY];
        return use_text(integer_radix_text(number as i64, radix, &mut buffer));
    }
    let mut buffer = [0u8; RADIX_TEXT_CAPACITY];
    use_text(radix_text(number, radix, &mut buffer))
}

/// The radix-`radix` digits of `integer` (|integer| < 2^53), written backwards into `buffer`.
fn integer_radix_text(
    integer: i64,
    radix: u32,
    buffer: &mut [u8; INTEGER_RADIX_CAPACITY],
) -> &[u8] {
    let base = nonzero(radix);
    let mut magnitude = integer.unsigned_abs();
    let mut start = buffer.len();
    while start > 0 {
        start -= 1;
        put(buffer, start, digit(magnitude % base));
        magnitude /= base;
        if magnitude == 0 {
            break;
        }
    }
    if integer < 0 {
        start = start.saturating_sub(1);
        put(buffer, start, b'-');
    }
    buffer.get(start..).unwrap_or_default()
}

/// Writes `byte` at `at` of `slots`, which the layout keeps inside them: a core-only build links no bounds panic.
fn put(slots: &mut [u8], at: usize, byte: u8) {
    if let Some(slot) = slots.get_mut(at) {
        *slot = byte;
    }
}

/// The digit of value `value` (below the radix).
fn digit(value: u64) -> u8 {
    RADIX_DIGITS
        .get(value as usize)
        .copied()
        .unwrap_or(RADIX_DIGITS[0])
}

/// The radix as a divisor no division panics on (2..=36 by its callers' proof).
fn nonzero(radix: u32) -> core::num::NonZeroU64 {
    core::num::NonZeroU64::new(u64::from(radix)).unwrap_or(core::num::NonZeroU64::MIN)
}

/// The whole part of the finite, non-negative `value` (its floor), by integer conversion alone, so a core-only build
/// needs no libm: from 2^52 every binary64 is whole.
fn whole_part(value: f64) -> f64 {
    if value < FRACTIONLESS_FROM {
        (value as u64) as f64
    } else {
        value
    }
}

/// 2^52: every binary64 of this magnitude or more is a whole number.
const FRACTIONLESS_FROM: f64 = (1_u64 << (f64::MANTISSA_DIGITS - 1)) as f64;

/// The least double greater than the finite, non-negative `value`.
fn next_double(value: f64) -> f64 {
    f64::from_bits(value.to_bits() + 1)
}

/// The power of two that scales a double's integer significand to its value (V8's
/// `Double::Exponent`): the subnormal exponent for a subnormal or zero.
fn binary_exponent(value: f64) -> i32 {
    const SIGNIFICAND_BITS: u32 = f64::MANTISSA_DIGITS - 1;
    const EXPONENT_MASK: u64 = (1 << (64 - 1 - SIGNIFICAND_BITS)) - 1;
    const BIAS: i32 = f64::MAX_EXP - 1 + SIGNIFICAND_BITS as i32;
    let biased = ((value.to_bits() >> SIGNIFICAND_BITS) & EXPONENT_MASK) as i32;
    if biased == 0 {
        1 - BIAS
    } else {
        biased - BIAS
    }
}
