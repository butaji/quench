//! Number::toString's shortest digits for the replay support: at each digit count the nearest decimal
//! (`number_format::precision`) when it reads back as the value, else the decimal beside it that does.
//! The beside case is the power-of-two boundary, whose rounding interval is narrower below the value:
//! 2^89 reads back from 6.189700196426902e26, not the nearer 6.1897001964269014e26's 16-digit
//! neighbour. A tie between two decimals that both read back takes the even one (ECMA-262 6.1.6.1.20).
use super::edges::integer_digits;
use super::number_format::{FORMAT_BYTES, MAX_PRECISION, precision};
use super::number_text::{DECIMAL_BASE, decimal};

/// The most significant digits a double's shortest round-trip decimal needs.
const SHORTEST_DIGITS: usize = 17;
/// The base a digit's parity is taken in.
const PARITY_BASE: u8 = 2;

/// The text of `value`'s shortest decimal in `text`, its length.
pub(super) fn shortest(value: f64, text: &mut [u8; FORMAT_BYTES]) -> usize {
    let mut beside = [0u8; FORMAT_BYTES];
    let mut written = 0;
    for digits in 1..=SHORTEST_DIGITS {
        written = precision(value, digits, text);
        let near = text.get(..written).unwrap_or_default();
        let far = beside_of(near, value, &mut beside)
            .filter(|&length| reads_back(beside.get(..length).unwrap_or_default(), value));
        let near_reads = reads_back(near, value);
        let take_far = match far {
            Some(_) if near_reads => last_digit_is_odd(near) && is_tie(value, digits),
            Some(_) => true,
            None => false,
        };
        if let (true, Some(length)) = (take_far, far) {
            if let (Some(head), Some(from)) = (text.get_mut(..length), beside.get(..length)) {
                head.copy_from_slice(from);
            }
            return length;
        }
        if near_reads {
            break;
        }
    }
    written
}

/// Whether the decimal `text` (a signed `toPrecision`-style text) reads back as `value`.
fn reads_back(text: &[u8], value: f64) -> bool {
    let body = text.strip_prefix(b"-").unwrap_or(text);
    decimal(body).unwrap_or(f64::NAN) == value.abs()
}

/// Whether `value`'s exact decimal ends in a five at digit `digits + 1`, so the two `digits`-digit
/// decimals beside it are equally near.
fn is_tie(value: f64, digits: usize) -> bool {
    let mut exact = [0u8; FORMAT_BYTES];
    let length = precision(value, MAX_PRECISION, &mut exact);
    let mut significant = [0u8; FORMAT_BYTES];
    let count = significant_digits(exact.get(..length).unwrap_or_default(), &mut significant);
    significant
        .get(..count)
        .and_then(|all| all.iter().rposition(|digit| *digit != b'0'))
        == Some(digits)
        && significant.get(digits) == Some(&b'5')
}

/// Whether the last nonzero significant digit of `text` is odd.
fn last_digit_is_odd(text: &[u8]) -> bool {
    let mut significant = [0u8; FORMAT_BYTES];
    let count = significant_digits(text, &mut significant);
    significant
        .get(..count)
        .and_then(|all| all.iter().rev().find(|digit| **digit != b'0'))
        .is_some_and(|digit| (digit - b'0') % PARITY_BASE != 0)
}

/// Writes the significant decimal digits of a `toPrecision`-style `text` into `out` (no sign, point
/// or exponent, no leading zeros), returning their count.
fn significant_digits(text: &[u8], out: &mut [u8; FORMAT_BYTES]) -> usize {
    let mut count = 0;
    for byte in text {
        match byte {
            b'e' => break,
            digit if digit.is_ascii_digit() => {
                if count == 0 && *digit == b'0' {
                    continue;
                }
                if let Some(slot) = out.get_mut(count) {
                    *slot = *digit;
                    count += 1;
                }
            }
            _ => {}
        }
    }
    count
}

/// The decimal beside `near` (a `precision` text of `value`) on the side of `value` that `near`
/// misses, written into `out`: its length, `None` when it would be zero.
fn beside_of(near: &[u8], value: f64, out: &mut [u8; FORMAT_BYTES]) -> Option<usize> {
    let body = near.strip_prefix(b"-").unwrap_or(near);
    let (significand, scale) = significand_and_scale(body);
    let far = if decimal(body).unwrap_or(f64::NAN) < value.abs() {
        significand + 1
    } else {
        significand.checked_sub(1).filter(|far| *far > 0)?
    };
    Some(write_decimal(far, scale, value.is_sign_negative(), out))
}

/// The significand of a decimal `body` (unsigned, at most 17 digits) and its power of ten: value = significand × 10^scale.
fn significand_and_scale(body: &[u8]) -> (u64, i32) {
    let (mantissa, exponent) = match body.iter().position(|byte| *byte == b'e') {
        Some(at) => (
            body.get(..at).unwrap_or_default(),
            exponent_of(body.get(at + 1..).unwrap_or_default()),
        ),
        None => (body, 0),
    };
    let (mut significand, mut fraction, mut point) = (0u64, 0i32, false);
    for byte in mantissa {
        match byte {
            b'.' => point = true,
            digit if digit.is_ascii_digit() => {
                significand = significand * u64::from(DECIMAL_BASE) + u64::from(digit - b'0');
                fraction += i32::from(point);
            }
            _ => {}
        }
    }
    (significand, exponent - fraction)
}

/// Writes `far × 10^scale` into `out` as `d.ddde±x`, with a minus sign first when `negative`: its length.
fn write_decimal(far: u64, scale: i32, negative: bool, out: &mut [u8; FORMAT_BYTES]) -> usize {
    let mut length = 0;
    if negative {
        put(out, &mut length, b'-');
    }
    integer_digits(far as i64, |digits| {
        for (index, digit) in digits.iter().enumerate() {
            if index == 1 {
                put(out, &mut length, b'.');
            }
            put(out, &mut length, *digit);
        }
        put(out, &mut length, b'e');
        integer_digits(i64::from(scale) + digits.len() as i64 - 1, |exponent| {
            for digit in exponent {
                put(out, &mut length, *digit);
            }
        });
    });
    length
}

/// Appends `byte` to `out` at `length`, when it fits.
fn put(out: &mut [u8; FORMAT_BYTES], length: &mut usize, byte: u8) {
    if let Some(slot) = out.get_mut(*length) {
        *slot = byte;
        *length += 1;
    }
}

/// The value of an exponent's digits, with their sign.
fn exponent_of(text: &[u8]) -> i32 {
    let (sign, digits) = match text.first() {
        Some(b'-') => (-1, text.get(1..).unwrap_or_default()),
        Some(b'+') => (1, text.get(1..).unwrap_or_default()),
        _ => (1, text),
    };
    sign * digits.iter().fold(0, |value, digit| {
        value * DECIMAL_BASE as i32 + i32::from(digit - b'0')
    })
}
