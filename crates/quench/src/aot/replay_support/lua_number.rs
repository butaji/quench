//! Lua 5.4's conversion of a text to a number (`tonumber` of a string, `lua_stringtonumber`): a numeral with optional
//! white space around it and an optional sign. A decimal integer that fits 63 bits is exact; a hexadecimal integer
//! wraps modulo 2^64, as Lua's does; a float takes its decimal or binary exponent. Any other text is no number. The
//! support edges that answer `tonumber` (`quench_lua_number`, `quench_lua_number_or`) are defined here too.
use super::edges::string_text;
use super::float_layout::power_of_two;
use super::value_encoding::ValueLayout;

/// The white space `isspace` admits around a numeral.
fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// The number of leading bytes of `text` that satisfy `accept`.
fn run(text: &[u8], accept: impl Fn(&u8) -> bool) -> usize {
    text.iter().take_while(|&&byte| accept(&byte)).count()
}

/// The Number `text` denotes as a Lua numeral, or `None` where it denotes none.
pub(super) fn parse(text: &[u8]) -> Option<f64> {
    let text = trim(text);
    let (negative, body) = match text.split_first() {
        Some((b'-', rest)) => (true, rest),
        Some((b'+', rest)) => (false, rest),
        _ => (false, text),
    };
    let magnitude = match body {
        [b'0', b'x' | b'X', hex @ ..] => hexadecimal(hex)?,
        _ => decimal(body)?,
    };
    Some(if negative { -magnitude } else { magnitude })
}

/// `text` without its leading and trailing white space.
fn trim(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|&byte| !is_space(byte)).unwrap_or(text.len());
    let end = text.iter().rposition(|&byte| !is_space(byte)).map_or(start, |last| last + 1);
    &text[start..end.max(start)]
}

/// The mantissa at the start of `body`: its length, whether it has a point, and its count of fraction digits. `None`
/// where it holds no digit.
fn mantissa(body: &[u8], digit: fn(&u8) -> bool) -> Option<(usize, bool, usize)> {
    let whole = run(body, digit);
    let point = body.get(whole) == Some(&b'.');
    let fraction = if point { run(&body[whole + 1..], digit) } else { 0 };
    if whole + fraction == 0 {
        return None;
    }
    Some((whole + usize::from(point) + fraction, point, fraction))
}

/// The exponent `rest` is: a marker from `markers`, an optional sign, and one or more decimal digits, and nothing more.
/// Saturates past any exponent that decides a value.
fn exponent_of(rest: &[u8], markers: &[u8]) -> Option<i64> {
    let [marker, tail @ ..] = rest else {
        return None;
    };
    if !markers.contains(marker) {
        return None;
    }
    let (negative, digits) = match tail {
        [b'-', digits @ ..] => (true, digits),
        [b'+', digits @ ..] => (false, digits),
        digits => (false, digits),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let value = digits
        .iter()
        .fold(0i64, |value, &digit| value.saturating_mul(10).saturating_add(i64::from(digit - b'0')));
    Some(if negative { -value } else { value })
}

/// A decimal numeral without its sign: an integer that fits 63 bits is exact, anything else a correctly rounded float.
fn decimal(body: &[u8]) -> Option<f64> {
    let (length, point, _) = mantissa(body, u8::is_ascii_digit)?;
    let rest = &body[length..];
    if !rest.is_empty() {
        exponent_of(rest, b"eE")?;
    }
    if !point && rest.is_empty() {
        if let Some(value) = integer(body) {
            return Some(value);
        }
    }
    core::str::from_utf8(body).ok()?.parse().ok()
}

/// The value of a decimal integer, if it fits in an i64.
fn integer(digits: &[u8]) -> Option<f64> {
    let mut value: u64 = 0;
    for &digit in digits {
        value = value.checked_mul(10)?.checked_add(u64::from(digit - b'0'))?;
    }
    (value <= i64::MAX as u64).then_some(value as f64)
}

/// A hexadecimal numeral without its sign and `0x`: an integer that wraps modulo 2^64, or a float with a binary
/// exponent.
fn hexadecimal(body: &[u8]) -> Option<f64> {
    let (length, point, fraction) = mantissa(body, u8::is_ascii_hexdigit)?;
    let rest = &body[length..];
    if !point && rest.is_empty() {
        let wrapped =
            body.iter().fold(0u64, |value, &byte| value.wrapping_mul(16).wrapping_add(hex_value(byte)));
        return Some(wrapped as i64 as f64);
    }
    let exponent = if rest.is_empty() { 0 } else { exponent_of(rest, b"pP")? };
    let significand = body[..length]
        .iter()
        .filter(|&&byte| byte != b'.')
        .fold(0f64, |value, &byte| value * 16.0 + hex_value(byte) as f64);
    Some(scale(significand, exponent - 4 * fraction as i64))
}

/// The value of one hexadecimal digit.
fn hex_value(byte: u8) -> u64 {
    char::from(byte).to_digit(16).map_or(0, u64::from)
}

/// `significand` times 2 to the `exponent`, in two steps so that neither power overflows where the product does not.
fn scale(significand: f64, exponent: i64) -> f64 {
    let exponent = exponent.clamp(-4096, 4096) as i32;
    let half = exponent / 2;
    significand * power_of_two(half) * power_of_two(exponent - half)
}

/// The Number of the text `string` as a Lua numeral (`tonumber`), or nil (`MaybeNumber`'s `undefined` bits) where it
/// is none.
///
/// # Safety
/// `string_text`'s contract, or `undefined`'s or `null`'s word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_lua_number(string: *const u8) -> f64 {
    // SAFETY: the caller's contract.
    let number = unsafe { numeral(string) };
    number.unwrap_or(f64::from_bits(ValueLayout::UNDEFINED_NUMBER))
}

/// The Number of the text `string` as a Lua numeral, or `default` where it is none (`tonumber(string) or default`).
///
/// # Safety
/// `string_text`'s contract, or `undefined`'s or `null`'s word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_lua_number_or(string: *const u8, default: f64) -> f64 {
    // SAFETY: the caller's contract.
    let number = unsafe { numeral(string) };
    number.unwrap_or(default)
}

/// The Number `string` holds as a Lua numeral, `None` where it holds none (`undefined` and `null` hold none).
///
/// # Safety
/// `string_text`'s contract.
unsafe fn numeral(string: *const u8) -> Option<f64> {
    match string.addr() as i64 {
        ValueLayout::NULL_WORD | ValueLayout::UNDEFINED_WORD => None,
        // SAFETY: the caller's contract.
        _ => parse(unsafe { string_text(string) }),
    }
}
