//! The edge rows a residual image calls (`aot::residual`): the process's arguments as
//! `process.argv` holds them, a string's Number (`number_text`), the line `console.log`
//! writes, and an int32 of a Number. Each is a function the image's lowering names by its
//! symbol; the link keeps the rows it names and drops the rest.
use super::number_text::{DECIMAL_BASE, EXPONENT_BIAS, FRACTION_BITS, FRACTION_MASK};

/// The longest executable path `process.argv[0]` holds.
const PATH_BYTES: usize = 4096;
/// The bytes a line holds before it is written in parts.
const LINE_BYTES: usize = 8192;
/// The most decimal digits a u64 holds: the digits of the widest integer a line writes.
const MAX_INTEGER_DIGITS: usize = 20;
/// The hidden bit of a binary64 significand, just above its fraction field.
const HIDDEN_BIT: u64 = 1 << FRACTION_BITS;
/// The mask of a binary64's 11-bit biased exponent field, once shifted down past the fraction.
const EXPONENT_FIELD_MASK: u64 = 0x7ff;
/// The biased exponent at which a binary64 significand's lowest bit is 2^0: the bias plus the
/// fraction bits.
const UNIT_EXPONENT: i64 = EXPONENT_BIAS as i64 + FRACTION_BITS as i64;
/// Bits of an int32, the width ToInt32 keeps of a Number's integer part.
const INT32_BITS: i64 = 32;
/// 2^63, past which a Number's integer part no longer fits an i64.
const TWO_63: f64 = 9_223_372_036_854_775_808.0;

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
pub unsafe extern "C" fn quench_argument(index: f64, length: *mut usize, entry: *const u8, entry_length: usize) -> *const u8 {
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

/// ECMAScript's ToInt32 of `value`: its integer part modulo 2^32, 0 for NaN and infinities.
#[unsafe(no_mangle)]
pub extern "C" fn quench_to_int32(value: f64) -> i32 {
    if value.is_nan() || value.is_infinite() {
        return 0;
    }
    if value.abs() < TWO_63 {
        return value as i64 as i32;
    }
    // At or past 2^63 the value is an integer whose low 32 bits are its mantissa shifted.
    let bits = value.to_bits();
    let exponent = ((bits >> FRACTION_BITS) & EXPONENT_FIELD_MASK) as i64 - UNIT_EXPONENT;
    let mantissa = (bits & FRACTION_MASK) | HIDDEN_BIT;
    let low = if exponent >= INT32_BITS { 0 } else { (mantissa << exponent) as u32 };
    if value < 0.0 { low.wrapping_neg() as i32 } else { low as i32 }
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
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), line.as_mut_ptr().add(LINE_LENGTH), bytes.len());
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
    line_append(if text.is_null() { b"undefined" } else { unsafe { core::slice::from_raw_parts(text, length) } });
}

/// Whether two byte strings are equal: a text comparison's edge row.
///
/// # Safety
/// Each pointer must address its length's readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_text_equal(a: *const u8, a_length: usize, b: *const u8, b_length: usize) -> i8 {
    // SAFETY: the caller's contract.
    let a = unsafe { core::slice::from_raw_parts(a, a_length) };
    // SAFETY: as above.
    let b = unsafe { core::slice::from_raw_parts(b, b_length) };
    i8::from(a == b)
}

/// Whether `text` begins with `prefix`: a `String.prototype.startsWith` edge row.
///
/// # Safety
/// Each pointer must address its length's readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_text_starts_with(text: *const u8, text_length: usize, prefix: *const u8, prefix_length: usize) -> i8 {
    // SAFETY: the caller's contract.
    let text = unsafe { core::slice::from_raw_parts(text, text_length) };
    // SAFETY: as above.
    let prefix = unsafe { core::slice::from_raw_parts(prefix, prefix_length) };
    i8::from(text.starts_with(prefix))
}

/// Appends the decimal digits of the integer `value`, as Number's `toString` writes an integer
/// below 2^53.
#[unsafe(no_mangle)]
pub extern "C" fn quench_line_integer(value: i64) {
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
    line_append(digits.get(at..).unwrap_or_default());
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
