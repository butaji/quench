//! The edge rows a residual image calls (`aot::residual`): the process's arguments as
//! `process.argv` holds them, a string's Number (`number_text`), the line `console.log`
//! writes. Each is a function the image's lowering names by its
//! symbol; the link keeps the rows it names and drops the rest.
use super::number_text::{DECIMAL_BASE, FRACTION_BITS, FRACTION_MASK, INFINITE_EXPONENT};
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
pub(super) fn integer_digits(value: i64, put_digits: impl FnOnce(&[u8])) {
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

/// The text a message or a string is built in (`quench_text_*`): its bytes, their length and capacity. It starts in
/// `TEXT_FIRST`, so building a short text allocates nothing, and moves to a larger arena block as it fills. The
/// collector reads its block's word as a root.
pub(super) static mut TEXT: (*mut u8, usize, usize) = (core::ptr::null_mut(), 0, 0);
/// The capacity of a text's first block: a static one, reused by every text.
const TEXT_FIRST_BYTES: usize = 256;
static mut TEXT_FIRST: [u8; TEXT_FIRST_BYTES] = [0; TEXT_FIRST_BYTES];

/// Starts a text.
#[unsafe(no_mangle)]
pub extern "C" fn quench_text_begin() {
    // SAFETY: the run's one thread owns the text and its first block.
    unsafe { TEXT = (core::ptr::addr_of_mut!(TEXT_FIRST).cast::<u8>(), 0, TEXT_FIRST_BYTES) };
}

/// Appends `bytes` to the message.
fn text_append(bytes: &[u8]) {
    // SAFETY: the run's one thread owns the text; a full block is copied to one with room first.
    unsafe {
        let (mut at, length, mut capacity) = TEXT;
        if length + bytes.len() > capacity {
            capacity = (2 * capacity).max(length + bytes.len());
            let (grown, _) = super::arena::grow_unzeroed(capacity, false);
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
    // SAFETY: the run's one thread owns the text; the caller's contract. A text still in the static first block, which
    // the next text reuses, moves to an arena block of its own.
    unsafe {
        let (at, written, _) = TEXT;
        *length = written;
        match (written, at == core::ptr::addr_of_mut!(TEXT_FIRST).cast::<u8>()) {
            (0, _) => core::ptr::null(),
            (_, false) => at,
            (_, true) => {
                let (kept, _) = super::arena::grow_unzeroed(written, false);
                core::ptr::copy_nonoverlapping(at, kept, written);
                kept
            }
        }
    }
}

/// Bytes of a string's length word, before its bytes (`closed_code::STRING_LENGTH_BYTES`).
const STRING_LENGTH_BYTES: usize = 8;

/// Ends the text as a string value: an arena copy of its length word then its bytes (`kinds::Val::Str`).
pub(super) extern "C" fn text_string() -> *const u8 {
    // SAFETY: the run's one thread owns the text, whose `written` bytes are at `at`; the copy has room for them past
    // its length word.
    unsafe {
        let (at, written, _) = TEXT;
        let string = super::arena::bytes_allocate(STRING_LENGTH_BYTES + written);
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

/// The implicit leading bit of a normal binary64's significand, just above its fraction field.
const LEADING_BIT: u64 = FRACTION_MASK + 1;
/// The bits a significand below `2 * LEADING_BIT` has above its leading bit's place.
const ABOVE_LEADING: u32 = u64::BITS - 1 - FRACTION_BITS;

/// `left % right` of two Numbers (ECMA-262 Number::remainder): the exact remainder with the dividend's sign, by
/// shift-and-subtract over the significands (musl's `fmod`), since an image links no C library.
#[unsafe(no_mangle)]
pub extern "C" fn quench_number_remainder(left: f64, right: f64) -> f64 {
    let (bits, divisor) = (left.to_bits(), right.to_bits());
    let magnitude = |bits: u64| bits << 1;
    if magnitude(divisor) == 0 || right.is_nan() || (bits >> FRACTION_BITS) & INFINITE_EXPONENT == INFINITE_EXPONENT {
        return (left * right) / (left * right);
    }
    if magnitude(bits) <= magnitude(divisor) {
        return if magnitude(bits) == magnitude(divisor) { 0.0 * left } else { left };
    }
    let (mut dividend, mut exponent) = significand(bits);
    let (divisor, divisor_exponent) = significand(divisor);
    loop {
        if dividend >= divisor {
            dividend -= divisor;
        }
        if dividend == 0 {
            return 0.0 * left;
        }
        if exponent == divisor_exponent {
            return scaled(dividend, exponent, bits >> (u64::BITS - 1));
        }
        dividend <<= 1;
        exponent -= 1;
    }
}

/// The significand of a finite nonzero binary64 `bits` with its leading bit at `LEADING_BIT`, and its exponent (a
/// subnormal's below 1, as its leading bit's shift says).
fn significand(bits: u64) -> (u64, i32) {
    let exponent = ((bits >> FRACTION_BITS) & INFINITE_EXPONENT) as i32;
    if exponent != 0 {
        return ((bits & FRACTION_MASK) | LEADING_BIT, exponent);
    }
    let fraction = bits & FRACTION_MASK;
    let shift = (fraction.leading_zeros() - ABOVE_LEADING) as i32;
    (fraction << shift, 1 - shift)
}

/// The binary64 of significand `value` (nonzero, below `2 * LEADING_BIT`) at `exponent`, with sign bit `sign`: its
/// leading bit moved to `LEADING_BIT`, then a normal or (exponent below 1) subnormal encoding.
fn scaled(mut value: u64, mut exponent: i32, sign: u64) -> f64 {
    let shift = (value.leading_zeros() - ABOVE_LEADING) as i32;
    value <<= shift;
    exponent -= shift;
    let bits = if exponent > 0 {
        (value - LEADING_BIT) | ((exponent as u64) << FRACTION_BITS)
    } else {
        value >> (1 - exponent)
    };
    f64::from_bits(bits | (sign << (u64::BITS - 1)))
}

/// The longest shortest round-trip decimal of a binary64: 17 significant digits.

/// `Number.prototype.toFixed(digits)` of `value` (`digits` in 0..=100, which the residual proved): the text in the
/// arena, its length in `length`. A non-finite value or one of magnitude 1e21 or more writes `Number::toString`.
///
/// # Safety
/// `length` must be writable.
pub(super) unsafe extern "C" fn number_fixed(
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
pub(super) unsafe extern "C" fn number_precision(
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

/// `Number.prototype.toString(radix)` of `value` (`radix` in 2..=36, which the residual proved): the text in the arena,
/// its length in `length`. The decimal radix and a non-finite value write `Number::toString`.
///
/// # Safety
/// `length` must be writable.
pub(super) unsafe extern "C" fn number_radix(value: f64, radix: i32, length: *mut usize) -> *const u8 {
    if radix == super::number_radix::DECIMAL_RADIX || !value.is_finite() {
        let mut text = [0u8; super::number_format::FORMAT_BYTES];
        let written = to_string(value, &mut text);
        // SAFETY: the caller's contract.
        return unsafe { arena_text(&text, written, length) };
    }
    // SAFETY: the caller's contract.
    super::number_radix::with_radix_text(value, radix as u32, |text| unsafe { arena_text(text, text.len(), length) })
}

/// `Number::toString(value)` (ECMA-262 6.1.6.1.20) in `text`: its byte count, the shortest digits laid out by the
/// point's position (`number_shortest`, the engine's own).
fn to_string(value: f64, text: &mut [u8; super::number_format::FORMAT_BYTES]) -> usize {
    let words: &[u8] = match value {
        value if value.is_nan() => b"NaN",
        value if value == f64::INFINITY => b"Infinity",
        value if value == f64::NEG_INFINITY => b"-Infinity",
        0.0 => b"0",
        value => {
            let (digits, count, point) = super::number_shortest::shortest(value);
            let mut at = 0;
            let mut put = |piece: &[u8]| {
                if let Some(slot) = text.get_mut(at..at + piece.len()) {
                    slot.copy_from_slice(piece);
                    at += piece.len();
                }
            };
            if value < 0.0 {
                put(b"-");
            }
            super::number_shortest::lay_out(digits.get(..count).unwrap_or_default(), point, &mut put);
            return at;
        }
    };
    if let Some(head) = text.get_mut(..words.len()) {
        head.copy_from_slice(words);
    }
    words.len()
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
    let copy = super::arena::bytes_allocate(bytes.len());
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
