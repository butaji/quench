//! The edge rows a residual image calls (`aot::residual`): the process's arguments as
//! `process.argv` holds them, a string's Number (`number_text`), the line `console.log`
//! writes. Each is a function the image's lowering names by its
//! symbol; the link keeps the rows it names and drops the rest.
use super::number_text::DECIMAL_BASE;
use super::readline_rules;

/// The line feed and carriage return as bytes (`readline_rules::line_ending` over bytes).
const BYTE_LINE_FEED: u8 = b'\n';
const BYTE_CARRIAGE_RETURN: u8 = b'\r';

/// The longest executable path `process.argv[0]` holds.
const PATH_BYTES: usize = 4096;
/// The bytes a line holds before it is written in parts.
const LINE_BYTES: usize = 8192;
/// The most decimal digits a u64 holds: the digits of the widest integer a line writes.
const MAX_INTEGER_DIGITS: usize = 20;

static mut PATH: [u8; PATH_BYTES] = [0; PATH_BYTES];
static mut LINE: [u8; LINE_BYTES] = [0; LINE_BYTES];
static mut LINE_LENGTH: usize = 0;

/// `process.argv.length`: the executable, the entry and the process's own arguments.
#[unsafe(no_mangle)]
pub extern "C" fn quench_argument_count() -> i32 {
    (super::system::argument_count() + 1) as i32
}

/// `process.argv[index]`: its bytes and their length in `length`, or null for an index that
/// names no element (`undefined`). Element 0 is the executable's path and 1 the entry's,
/// `entry_length` bytes at `entry`, as the engine's image lays them out (`image_driver`).
///
/// # Safety
/// `length` must be writable; `entry` must address `entry_length` bytes that outlive the run.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_argument(
    index: f64,
    length: *mut usize,
    entry: *const u8,
    entry_length: usize,
) -> *const u8 {
    let count = quench_argument_count() as f64;
    if !(index >= 0.0 && index < count && index == (index as u64) as f64) {
        return core::ptr::null();
    }
    let bytes: &[u8] = match index as usize {
        // SAFETY: the run's one thread owns the path buffer.
        0 => unsafe {
            let path = &mut *(&raw mut PATH);
            let written = super::system::executable_path(path);
            path.get(..written).unwrap_or_default()
        },
        // SAFETY: the caller's contract.
        1 => unsafe { core::slice::from_raw_parts(entry, entry_length) },
        at => super::system::argument(at - 1).unwrap_or(&[]),
    };
    // SAFETY: the caller's contract.
    unsafe { *length = bytes.len() };
    bytes.as_ptr()
}

/// The standard input's descriptor.
const STANDARD_INPUT: i32 = 0;

/// Reads up to `capacity` bytes of standard input into `buffer` with one `read` call: the byte count,
/// 0 at end of input, negative on error. The program scans the bytes for line endings (`readline_rules`).
///
/// # Safety
/// `buffer` must address `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_input_read(buffer: *mut u8, capacity: usize) -> isize {
    // SAFETY: the caller's contract.
    unsafe { super::system::read(STANDARD_INPUT, buffer, capacity) }
}

/// The first line ending in the `length` bytes at `buffer` from index `from` (`readline_rules`): the
/// index where that line's text ends, in `end`, and where the next line begins, in `next`; 1 when a
/// line ending is found, 0 when none is.
///
/// # Safety
/// `buffer` must address `length` readable bytes; `end` and `next` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_input_line_end(
    buffer: *const u8,
    length: usize,
    from: usize,
    end: *mut usize,
    next: *mut usize,
) -> i32 {
    // SAFETY: the caller's contract.
    let bytes = unsafe { core::slice::from_raw_parts(buffer, length) };
    let found = readline_rules::line_ending(bytes, from, BYTE_LINE_FEED, BYTE_CARRIAGE_RETURN);
    let Some((line_end, line_next)) = found else {
        return 0;
    };
    // SAFETY: the caller's contract.
    unsafe {
        *end = line_end;
        *next = line_next;
    }
    1
}

/// The Number of the `length` bytes at `text` (`+text`), NaN for null (`+undefined`).
///
/// # Safety
/// A non-null `text` must address `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_string_number(text: *const u8, length: usize) -> f64 {
    if text.is_null() {
        return f64::NAN;
    }
    // SAFETY: the caller's contract.
    super::number_text::parse(unsafe { core::slice::from_raw_parts(text, length) })
}

/// Appends `bytes` to the line, writing the line first where they do not fit.
fn line_append(bytes: &[u8]) {
    // SAFETY: the run's one thread owns the line.
    unsafe {
        let line = &mut *(&raw mut LINE);
        if LINE_LENGTH + bytes.len() > LINE_BYTES {
            super::quench_put(1, line.as_ptr(), LINE_LENGTH);
            LINE_LENGTH = 0;
            if bytes.len() > LINE_BYTES {
                return super::quench_put(1, bytes.as_ptr(), bytes.len());
            }
        }
        // The check above leaves room for `bytes` past the line's end.
        core::ptr::copy_nonoverlapping(
            bytes.as_ptr(),
            line.as_mut_ptr().add(LINE_LENGTH),
            bytes.len(),
        );
        LINE_LENGTH += bytes.len();
    }
}

/// Appends the `length` bytes at `text` to the line, `undefined` for null.
///
/// # Safety
/// A non-null `text` must address `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_line_text(text: *const u8, length: usize) {
    // SAFETY: the caller's contract.
    line_append(if text.is_null() {
        b"undefined"
    } else {
        unsafe { core::slice::from_raw_parts(text, length) }
    });
}

/// Appends the decimal digits of the integer `value`, as Number's `toString` writes an integer
/// below 2^53.
#[unsafe(no_mangle)]
pub extern "C" fn quench_line_integer(value: i64) {
    integer_digits(value, line_append);
}

/// Hands `put` the decimal digits of the integer `value`, as Number's `toString` writes an integer below 2^53.
fn integer_digits(value: i64, put_digits: impl FnOnce(&[u8])) {
    let mut digits = [0u8; MAX_INTEGER_DIGITS];
    let mut at = MAX_INTEGER_DIGITS;
    let mut rest = value.unsigned_abs();
    let mut put = |byte: u8| {
        at -= 1;
        if let Some(slot) = digits.get_mut(at) {
            *slot = byte;
        }
    };
    loop {
        put(b'0' + (rest % u64::from(DECIMAL_BASE)) as u8);
        rest /= u64::from(DECIMAL_BASE);
        if rest == 0 {
            break;
        }
    }
    if value < 0 {
        put(b'-');
    }
    put_digits(digits.get(at..).unwrap_or_default());
}

/// The text an error's message is built in (`quench_text_*`): arena bytes, its length and capacity, moved to a
/// larger block as it fills.
static mut TEXT: (*mut u8, usize, usize) = (core::ptr::null_mut(), 0, 0);
/// The capacity of a message's first block.
const TEXT_FIRST_BYTES: usize = 64;

/// Starts an error's message.
#[unsafe(no_mangle)]
pub extern "C" fn quench_text_begin() {
    // SAFETY: the run's one thread owns the text.
    unsafe { TEXT = (core::ptr::null_mut(), 0, 0) };
}

/// Appends `bytes` to the message.
fn text_append(bytes: &[u8]) {
    // SAFETY: the run's one thread owns the text; a full block is copied to one with room first.
    unsafe {
        let (mut at, length, mut capacity) = TEXT;
        if length + bytes.len() > capacity {
            capacity = (2 * capacity)
                .max(length + bytes.len())
                .max(TEXT_FIRST_BYTES);
            let grown = super::arena::quench_arena_allocate(capacity);
            if length > 0 {
                core::ptr::copy_nonoverlapping(at, grown, length);
            }
            at = grown;
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), at.add(length), bytes.len());
        TEXT = (at, length + bytes.len(), capacity);
    }
}

/// Appends the `length` bytes at `text` to the message, `undefined` for null.
///
/// # Safety
/// A non-null `text` must address `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_text_bytes(text: *const u8, length: usize) {
    // SAFETY: the caller's contract.
    text_append(if text.is_null() {
        b"undefined"
    } else {
        unsafe { core::slice::from_raw_parts(text, length) }
    });
}

/// Appends the decimal digits of the integer `value` to the message.
#[unsafe(no_mangle)]
pub extern "C" fn quench_text_integer(value: i64) {
    integer_digits(value, text_append);
}

/// Ends the message: its bytes (null for an empty one), their length written to `length`.
///
/// # Safety
/// `length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_text_end(length: *mut usize) -> *const u8 {
    // SAFETY: the run's one thread owns the text; the caller's contract.
    unsafe {
        let (at, written, _) = TEXT;
        *length = written;
        at
    }
}

/// Bytes of a string's length word, before its bytes (`closed_code::STRING_LENGTH_BYTES`).
const STRING_LENGTH_BYTES: usize = 8;

/// Ends the text as a string value: an arena copy of its length word then its bytes (`kinds::Val::Str`).
#[unsafe(no_mangle)]
pub extern "C" fn quench_text_string() -> *const u8 {
    // SAFETY: the run's one thread owns the text, whose `written` bytes are at `at`; the copy has room for them past
    // its length word.
    unsafe {
        let (at, written, _) = TEXT;
        let string = super::arena::quench_arena_allocate(STRING_LENGTH_BYTES + written);
        string.cast::<usize>().write_unaligned(written);
        if written > 0 {
            core::ptr::copy_nonoverlapping(at, string.add(STRING_LENGTH_BYTES), written);
        }
        string
    }
}

/// The time value `new Date()` holds: the time now in whole milliseconds since the epoch.
#[unsafe(no_mangle)]
pub extern "C" fn quench_time_value() -> f64 {
    super::system::time_value()
}

/// `Math.log` of a Number: the engine's own body (`staged::fdlibm_exponential::log`).
#[unsafe(no_mangle)]
pub extern "C" fn quench_math_log(x: f64) -> f64 {
    super::fdlibm_exponential::log(x)
}

/// `Math.pow` of two Numbers (`Number::exponentiate`): the engine's own body (`staged::fdlibm_exponential::power`).
#[unsafe(no_mangle)]
pub extern "C" fn quench_math_pow(base: f64, exponent: f64) -> f64 {
    super::fdlibm_exponential::power(base, exponent)
}

/// The longest shortest round-trip decimal of a binary64: 17 significant digits.
const SHORTEST_DIGITS: usize = 17;

/// `Number.prototype.toFixed(digits)` of `value` (`digits` in 0..=100, which the residual proved): the text in the
/// arena, its length in `length`. A non-finite value or one of magnitude 1e21 or more writes `Number::toString`.
///
/// # Safety
/// `length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_number_fixed(
    value: f64,
    digits: i32,
    length: *mut usize,
) -> *const u8 {
    let mut text = [0u8; super::number_format::FORMAT_BYTES];
    let written =
        match value.is_finite() && value.abs() < super::number_format::FIXED_EXPONENTIAL_FROM {
            true => super::number_format::fixed(value, digits as usize, &mut text),
            false => to_string(value, &mut text),
        };
    // SAFETY: the caller's contract.
    unsafe { arena_text(&text, written, length) }
}

/// `Number.prototype.toPrecision(digits)` of `value` (`digits` in 1..=100, which the residual proved): the text in
/// the arena, its length in `length`. A non-finite value writes `Number::toString`.
///
/// # Safety
/// `length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_number_precision(
    value: f64,
    digits: i32,
    length: *mut usize,
) -> *const u8 {
    let mut text = [0u8; super::number_format::FORMAT_BYTES];
    let written = match value.is_finite() {
        true => super::number_format::precision(value, digits as usize, &mut text),
        false => to_string(value, &mut text),
    };
    // SAFETY: the caller's contract.
    unsafe { arena_text(&text, written, length) }
}

/// The most bytes `Number::toString` writes: a sign, 17 digits, `0.` and five zeros, or `e-324`.
const NUMBER_TEXT_BYTES: usize = 32;
/// The largest exponent `Number::toString` writes without exponential notation (step 6 and 7: `n` at most 21).
const PLAIN_EXPONENT_MAX: i32 = 21;
/// The smallest exponent it writes as `0.` and zeros (step 8: `n` above -6).
const PLAIN_EXPONENT_MIN: i32 = -6;

/// `Number::toString(value)` (ECMA-262 6.1.6.1.20) in `text`: its byte count. The digits are the fewest whose correctly
/// rounded decimal reads back as the value (`toPrecision`'s digits at that count, `number_format::precision`), laid
/// out by the exponent's range: integer, fraction, `0.` and zeros, or exponential.
fn to_string(value: f64, text: &mut [u8; super::number_format::FORMAT_BYTES]) -> usize {
    let words: &[u8] = match value {
        value if value.is_nan() => b"NaN",
        value if value == f64::INFINITY => b"Infinity",
        value if value == f64::NEG_INFINITY => b"-Infinity",
        0.0 => b"0",
        value => {
            let written = shortest(value, text);
            let mut laid = [0u8; NUMBER_TEXT_BYTES];
            let count = lay_out(text.get(..written).unwrap_or_default(), &mut laid);
            if let (Some(head), Some(laid)) = (text.get_mut(..count), laid.get(..count)) {
                head.copy_from_slice(laid);
            }
            return count;
        }
    };
    if let Some(head) = text.get_mut(..words.len()) {
        head.copy_from_slice(words);
    }
    words.len()
}

/// The text of `value`'s shortest decimal in `text`, its length: at each digit count the nearest
/// decimal (`precision`) when it reads back as `value`, else the decimal beside it on the far side
/// that does. The far side is the one case: at a power of two the rounding interval is narrower
/// below the value, so 2^89 reads back from 6.189700196426902e26 but not the nearer 6.1897001964269014e26's
/// 16-digit neighbour (Number::toString takes the closest decimal of the fewest digits that reads back).
fn shortest(value: f64, text: &mut [u8; super::number_format::FORMAT_BYTES]) -> usize {
    let mut beside = [0u8; super::number_format::FORMAT_BYTES];
    let mut written = 0;
    for digits in 1..=SHORTEST_DIGITS {
        written = super::number_format::precision(value, digits, text);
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

/// Whether `value`'s exact decimal ends in a five at digit `digits + 1`, so the two `digits`-digit
/// decimals beside it are equally near, and Number::toString takes the even one.
fn is_tie(value: f64, digits: usize) -> bool {
    let mut exact = [0u8; super::number_format::FORMAT_BYTES];
    let length = super::number_format::precision(value, super::number_format::MAX_PRECISION, &mut exact);
    let mut significant = [0u8; super::number_format::FORMAT_BYTES];
    let count = significant_digits(exact.get(..length).unwrap_or_default(), &mut significant);
    significant.get(..count).and_then(|all| all.iter().rposition(|digit| *digit != b'0')) == Some(digits)
        && significant.get(digits) == Some(&b'5')
}

/// Whether the last nonzero significant digit of `text` is odd.
fn last_digit_is_odd(text: &[u8]) -> bool {
    let mut significant = [0u8; super::number_format::FORMAT_BYTES];
    let count = significant_digits(text, &mut significant);
    significant
        .get(..count)
        .and_then(|all| all.iter().rev().find(|digit| **digit != b'0'))
        .is_some_and(|digit| (digit - b'0') % 2 == 1)
}

/// Writes the significant decimal digits of a `toPrecision`-style `text` into `out` (no sign or
/// point, no leading zeros, no exponent), returning their count.
fn significant_digits(text: &[u8], out: &mut [u8; super::number_format::FORMAT_BYTES]) -> usize {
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

/// Whether the decimal `text` (a signed `toPrecision`-style text) reads back as `value`.
fn reads_back(text: &[u8], value: f64) -> bool {
    let body = text.strip_prefix(b"-").unwrap_or(text);
    super::number_text::decimal(body).unwrap_or(f64::NAN) == value.abs()
}

/// The decimal beside `near` (a `precision` text of `value`) on the side of `value` that `near`
/// misses, written into `out` as `d.ddde±x` with `value`'s sign: its length, `None` when it is zero.
fn beside_of(near: &[u8], value: f64, out: &mut [u8; super::number_format::FORMAT_BYTES]) -> Option<usize> {
    let body = near.strip_prefix(b"-").unwrap_or(near);
    let (mantissa, exponent) = match body.iter().position(|byte| *byte == b'e') {
        Some(at) => (body.get(..at).unwrap_or_default(), exponent_of(body.get(at + 1..).unwrap_or_default())),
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
    let far = if super::number_text::decimal(body).unwrap_or(f64::NAN) < value.abs() {
        significand + 1
    } else {
        significand.checked_sub(1).filter(|far| *far > 0)?
    };
    let scale = exponent - fraction;
    let mut length = 0;
    if value.is_sign_negative() {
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
        integer_digits(i64::from(scale) + digits.len() as i64 - 1, |exponent_digits| {
            for digit in exponent_digits {
                put(out, &mut length, *digit);
            }
        });
    });
    Some(length)
}

/// Appends `byte` to `out` at `length`, when it fits.
fn put(out: &mut [u8; super::number_format::FORMAT_BYTES], length: &mut usize, byte: u8) {
    if let Some(slot) = out.get_mut(*length) {
        *slot = byte;
        *length += 1;
    }
}

/// The value of an exponent's digits, with its sign.
fn exponent_of(text: &[u8]) -> i32 {
    let (sign, digits) = match text.first() {
        Some(b'-') => (-1, text.get(1..).unwrap_or_default()),
        Some(b'+') => (1, text.get(1..).unwrap_or_default()),
        _ => (1, text),
    };
    sign * digits.iter().fold(0, |value, digit| value * DECIMAL_BASE as i32 + i32::from(digit - b'0'))
}

/// Lays out `precise`, a `toPrecision` text (fixed or exponential), as `Number::toString` writes its digits `s` and
/// exponent `n` (the value is `0.s * 10^n`): its byte count in `out`.
fn lay_out(precise: &[u8], out: &mut [u8; NUMBER_TEXT_BYTES]) -> usize {
    let negative = precise.first() == Some(&b'-');
    let body = if negative {
        precise.get(1..).unwrap_or_default()
    } else {
        precise
    };
    let (mantissa, exponent) = match body.iter().position(|byte| *byte == b'e') {
        Some(at) => (body.get(..at).unwrap_or_default(), body.get(at + 1..)),
        None => (body, None),
    };
    let mut digits = [0u8; NUMBER_TEXT_BYTES];
    let (mut count, mut whole) = (0usize, None);
    for byte in mantissa {
        match byte {
            b'.' => whole = Some(count),
            digit if digit.is_ascii_digit() => {
                if let Some(slot) = digits.get_mut(count) {
                    *slot = *digit;
                    count += 1;
                }
            }
            _ => {}
        }
    }
    let mut n = whole.unwrap_or(count) as i32;
    if let Some(exponent) = exponent {
        let (sign, magnitude) = match exponent.first() {
            Some(b'-') => (-1i32, exponent.get(1..).unwrap_or_default()),
            Some(b'+') => (1, exponent.get(1..).unwrap_or_default()),
            _ => (1, exponent),
        };
        let value = magnitude.iter().fold(0i32, |value, digit| {
            value
                .wrapping_mul(DECIMAL_BASE as i32)
                .wrapping_add(i32::from(digit.wrapping_sub(b'0')))
        });
        n = sign.wrapping_mul(value).wrapping_add(1);
    }
    let lead = digits
        .get(..count)
        .unwrap_or_default()
        .iter()
        .take_while(|digit| **digit == b'0')
        .count();
    n = n.wrapping_sub(lead as i32);
    let mut s = digits.get(lead..count).unwrap_or_default();
    while let [rest @ .., b'0'] = s {
        s = rest;
    }
    let k = s.len() as i32;
    let mut at = 0;
    let mut put = |bytes: &[u8]| {
        for byte in bytes {
            if let Some(slot) = out.get_mut(at) {
                *slot = *byte;
                at += 1;
            }
        }
    };
    if negative {
        put(b"-");
    }
    if k <= n && n <= PLAIN_EXPONENT_MAX {
        put(s);
        (k..n).for_each(|_| put(b"0"));
    } else if 0 < n && n <= PLAIN_EXPONENT_MAX {
        put(s.get(..n as usize).unwrap_or_default());
        put(b".");
        put(s.get(n as usize..).unwrap_or_default());
    } else if PLAIN_EXPONENT_MIN < n && n <= 0 {
        put(b"0.");
        (n..0).for_each(|_| put(b"0"));
        put(s);
    } else {
        let (first, rest) = (
            s.get(..1).unwrap_or_default(),
            s.get(1..).unwrap_or_default(),
        );
        put(first);
        if !rest.is_empty() {
            put(b".");
            put(rest);
        }
        let exponent = i64::from(n) - 1;
        put(if exponent < 0 { b"e-" } else { b"e+" });
        integer_digits(exponent.abs(), |digits| put(digits));
    }
    at
}

/// Appends `Number::toString(value)` to the line.
#[unsafe(no_mangle)]
pub extern "C" fn quench_line_number(value: f64) {
    let mut text = [0u8; super::number_format::FORMAT_BYTES];
    let written = to_string(value, &mut text);
    line_append(text.get(..written).unwrap_or_default());
}

/// Appends `Number::toString(value)` to the message.
#[unsafe(no_mangle)]
pub extern "C" fn quench_text_number(value: f64) {
    let mut text = [0u8; super::number_format::FORMAT_BYTES];
    let written = to_string(value, &mut text);
    text_append(text.get(..written).unwrap_or_default());
}

/// Copies the first `written` bytes of `text` into the arena: their address, the count in `length`.
///
/// # Safety
/// `length` must be writable.
unsafe fn arena_text(text: &[u8], written: usize, length: *mut usize) -> *const u8 {
    let bytes = text.get(..written).unwrap_or_default();
    let copy = super::arena::quench_arena_allocate(bytes.len());
    // SAFETY: the arena gives `bytes.len()` writable bytes at `copy`; `length` is the caller's.
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), copy, bytes.len());
        *length = bytes.len();
    }
    copy
}

/// Appends the space `console.log` writes between its arguments.
#[unsafe(no_mangle)]
pub extern "C" fn quench_line_space() {
    line_append(b" ");
}

/// Ends the line and writes it to standard output.
#[unsafe(no_mangle)]
pub extern "C" fn quench_line_end() {
    line_append(b"\n");
    // SAFETY: the run's one thread owns the line.
    unsafe {
        super::quench_put(1, (&raw const LINE).cast(), LINE_LENGTH);
        LINE_LENGTH = 0;
    }
}
