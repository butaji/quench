//! Number.prototype.toFixed and toPrecision texts (ECMA-262 21.1.3.3, 21.1.3.5) of finite Numbers, exact: the
//! binary64's decimal expansion from a fixed-size big integer, rounded half up (a tie takes the larger digits).
//! Core alone, so a residual image's edge rows run this same file (`aot::replay_support`), mounted beside
//! `float_layout.rs`.

use super::float_layout::BINARY64;

/// Console inspection preserves negative zero. String conversion uses ordinary decimal text.
pub fn inspect_number<T>(n: f64, text: impl FnOnce(&str) -> T, decimal: impl FnOnce() -> T) -> T {
    if n.to_bits() == (-0.0_f64).to_bits() {
        return text("-0");
    }
    decimal()
}

/// The magnitude from which `toFixed` writes `Number::toString` instead (step 8).
pub const FIXED_EXPONENTIAL_FROM: f64 = 1e21;
/// The most bytes a `fixed` or `precision` text takes.
pub const FORMAT_BYTES: usize = 128;

/// Limbs (32 bits each) of the exact big integer: enough for 2^1024 and for 2^53 * 5^1074.
const LIMBS: usize = 82;
/// Most decimal digits of an exact binary64 significand (767 at most).
const DIGITS_MAX: usize = 800;
/// Most 9-digit chunks that hold `DIGITS_MAX` digits.
const CHUNKS_MAX: usize = 90;
/// Decimal digits in one chunk split off by a division by `CHUNK_BASE`.
const CHUNK_DIGITS: usize = 9;
/// Divisor that splits one chunk of nine decimal digits off a big integer.
const CHUNK_BASE: u32 = 1_000_000_000;
/// Scratch length for rounded digits: one more than the largest kept count, for a carry.
const ROUND_MAX: usize = FORMAT_BYTES;
/// Largest digit count `precision` keeps.
pub const MAX_PRECISION: usize = 100;
/// Radix of the decimal digits.
const DECIMAL: u32 = 10;
/// Most decimal digits of a u64.
const U64_DECIMAL_MAX: usize = 20;
/// Radix of the binary significand, used to scale by 2^e.
const BINARY: u32 = 2;
/// Radix used to scale by 5^k for negative binary exponents.
const QUINARY: u32 = 5;
/// Bits in one big-integer limb.
pub const LIMB_BITS: u32 = 32;
/// Power of two multiplied in one step (2^16).
const POW2_STEP: u32 = 1 << 16;
/// Exponent of `POW2_STEP`.
const POW2_STEP_EXP: u32 = 16;
/// Power of five multiplied in one step (5^13).
const POW5_STEP: u32 = 1_220_703_125;
/// Exponent of `POW5_STEP`.
const POW5_STEP_EXP: u32 = 13;
pub const FRACTION_BITS: u32 = BINARY64.fraction_bits;
pub const FRACTION_MASK: u64 = BINARY64.fraction_mask();
pub const HIDDEN_BIT: u64 = BINARY64.implicit_bit();
pub const SIGN_MASK: u64 = BINARY64.sign_bit();
pub const SUBNORMAL_EXPONENT: i64 = BINARY64.subnormal_exponent() as i64;
/// Smallest digit that rounds up (round half up).
pub const HALF_DIGIT: u8 = 5;
/// Largest decimal digit.
const NINE: u8 = 9;
/// `toPrecision` uses exponential form below this exponent.
const MIN_FIXED_EXPONENT: i64 = -6;

/// Exact decimal digits of a positive finite binary64: the value is `digits` times 10^(-`scale`).
struct Exact {
    /// Decimal digits, most significant first, without leading zeros.
    digits: [u8; DIGITS_MAX],
    /// How many entries of `digits` are used.
    len: usize,
    /// Power of ten the digit string is divided by.
    scale: i64,
}

/// Writes ASCII bytes into the caller's buffer, dropping any that do not fit.
struct Writer<'a> {
    /// The caller's buffer.
    out: &'a mut [u8; FORMAT_BYTES],
    /// Bytes written so far.
    len: usize,
}

impl<'a> Writer<'a> {
    /// Starts an empty text in `out`.
    fn new(out: &'a mut [u8; FORMAT_BYTES]) -> Self {
        Writer { out, len: 0 }
    }

    /// Appends one byte when there is room.
    fn put(&mut self, byte: u8) {
        if let Some(slot) = self.out.get_mut(self.len) {
            *slot = byte;
            self.len += 1;
        }
    }

    /// Returns the number of bytes written.
    fn finish(self) -> usize {
        self.len
    }
}

/// Multiplies the big integer in place by `factor`.
fn mul_small(big: &mut [u32; LIMBS], factor: u32) {
    let mut carry: u64 = 0;
    for limb in big.iter_mut() {
        let cur = u64::from(*limb) * u64::from(factor) + carry;
        *limb = cur as u32;
        carry = cur >> LIMB_BITS;
    }
}

/// Multiplies the big integer in place by `base` raised to `times`, where `base` is 2 or 5.
fn mul_power(big: &mut [u32; LIMBS], base: u32, times: u32) {
    let (step, step_exp) = if base == BINARY {
        (POW2_STEP, POW2_STEP_EXP)
    } else {
        (POW5_STEP, POW5_STEP_EXP)
    };
    let mut left = times;
    while left >= step_exp {
        mul_small(big, step);
        left -= step_exp;
    }
    for _ in 0..left {
        mul_small(big, base);
    }
}

/// Divides the big integer in place by `divisor` and returns the remainder.
fn div_small(big: &mut [u32; LIMBS], divisor: u32) -> u32 {
    let div = u64::from(divisor);
    let mut rem: u64 = 0;
    for limb in big.iter_mut().rev() {
        let cur = (rem << LIMB_BITS) | u64::from(*limb);
        *limb = (cur / div) as u32;
        rem = cur % div;
    }
    rem as u32
}

/// Returns the number of decimal digits of `value` (at least one).
fn decimal_width(value: u32) -> usize {
    let mut width = 1;
    let mut rest = value / DECIMAL;
    while rest > 0 {
        width += 1;
        rest /= DECIMAL;
    }
    width
}

/// Appends the lowest `width` decimal digits of `chunk` (at most nine), most significant first.
fn push_chunk(value: &mut Exact, chunk: u32, width: usize) {
    let mut digits = [0u8; CHUNK_DIGITS];
    let mut rest = chunk;
    for slot in digits.iter_mut().rev() {
        *slot = (rest % DECIMAL) as u8;
        rest /= DECIMAL;
    }
    for &digit in digits.iter().skip(CHUNK_DIGITS.saturating_sub(width)) {
        if let Some(slot) = value.digits.get_mut(value.len) {
            *slot = digit;
        }
        value.len += 1;
    }
}

/// Returns `buf[index]`, or zero past its end.
fn byte_at(buf: &[u8], index: usize) -> u8 {
    buf.get(index).copied().unwrap_or(0)
}

/// Returns the decimal digit at `index` of `value`, or zero past its digits.
fn digit_at(value: &Exact, index: usize) -> u8 {
    if index < value.len {
        byte_at(&value.digits, index)
    } else {
        0
    }
}

/// A positive finite binary64 given its bits without the sign as its significand and the binary exponent of the
/// significand's lowest bit: value = significand * 2^exponent.
pub fn decoded(magnitude: u64) -> (u64, i64) {
    let (significand, exponent) = BINARY64.parts(magnitude);
    (significand, i64::from(exponent))
}

/// The big integer N with value = N * 10^(-scale) for `significand * 2^exponent`, and that scale.
fn scale_to_integer(significand: u64, exponent: i64) -> ([u32; LIMBS], i64) {
    let mut big = [0u32; LIMBS];
    if let Some(low) = big.get_mut(0) {
        *low = significand as u32;
    }
    if let Some(high) = big.get_mut(1) {
        *high = (significand >> LIMB_BITS) as u32;
    }
    let scale = if exponent >= 0 {
        mul_power(&mut big, BINARY, exponent as u32);
        0
    } else {
        // m * 2^-k = m * 5^k / 10^k
        mul_power(&mut big, QUINARY, exponent.unsigned_abs() as u32);
        -exponent
    };
    (big, scale)
}

/// Splits `big` into 9-digit chunks, least significant first, and returns how many there are.
fn split_chunks(big: &mut [u32; LIMBS], chunks: &mut [u32; CHUNKS_MAX]) -> usize {
    let mut count = 0usize;
    while count < CHUNKS_MAX && big.iter().any(|&limb| limb != 0) {
        let rem = div_small(big, CHUNK_BASE);
        if let Some(slot) = chunks.get_mut(count) {
            *slot = rem;
        }
        count += 1;
    }
    count
}

/// The decimal digits of the first `count` chunks (least significant first), most significant first, with `scale`.
fn digits_of_chunks(chunks: &[u32; CHUNKS_MAX], count: usize, scale: i64) -> Exact {
    let mut value = Exact {
        digits: [0u8; DIGITS_MAX],
        len: 0,
        scale,
    };
    let mut index = count;
    while index > 0 {
        index -= 1;
        if let Some(&chunk) = chunks.get(index) {
            let width = if index + 1 == count {
                decimal_width(chunk)
            } else {
                CHUNK_DIGITS
            };
            push_chunk(&mut value, chunk, width);
        }
    }
    value
}

/// Computes the exact decimal expansion of a positive finite binary64 given its bits without the sign.
fn exact_decimal(magnitude: u64) -> Exact {
    let (significand, exponent) = decoded(magnitude);
    let (mut big, scale) = scale_to_integer(significand, exponent);
    let mut chunks = [0u32; CHUNKS_MAX];
    let count = split_chunks(&mut big, &mut chunks);
    digits_of_chunks(&chunks, count, scale)
}

/// Keeps the leading `kept` digits of `value` (zeros past its end, none when `kept` is not
/// positive), adds one when the first dropped digit is five or more (round half up), and writes
/// the digits into `out`. Returns how many were written; the result is never empty.
fn round_leading(value: &Exact, kept: i64, out: &mut [u8; ROUND_MAX]) -> usize {
    let count = if kept > 0 {
        (kept as usize).min(ROUND_MAX - 1)
    } else {
        0
    };
    for (index, slot) in out.iter_mut().take(count).enumerate() {
        *slot = digit_at(value, index);
    }
    let dropped = if kept >= 0 {
        digit_at(value, kept as usize)
    } else {
        0
    };

    if dropped >= HALF_DIGIT && increment_kept(out, count) {
        return one_followed_by_zeros(out, count);
    }
    if count == 0 {
        if let Some(slot) = out.get_mut(0) {
            *slot = 0;
        }
        return 1;
    }
    count
}

/// Adds one to the first `count` digits of `out`, carrying through nines; true when every digit was a nine.
fn increment_kept(out: &mut [u8; ROUND_MAX], count: usize) -> bool {
    for index in (0..count).rev() {
        if let Some(slot) = out.get_mut(index) {
            if *slot != NINE {
                *slot += 1;
                return false;
            }
            *slot = 0;
        }
    }
    true
}

/// Turns the `count` cleared digits of `out` into a one followed by zeros, and returns the new length.
fn one_followed_by_zeros(out: &mut [u8; ROUND_MAX], count: usize) -> usize {
    for index in (0..count).rev() {
        let prev = byte_at(out, index);
        if let Some(slot) = out.get_mut(index + 1) {
            *slot = prev;
        }
    }
    if let Some(slot) = out.get_mut(0) {
        *slot = 1;
    }
    count + 1
}

/// Index of the first nonzero digit among the first `len` digits, or the last one when all are zero.
fn first_nonzero(digits: &[u8], len: usize) -> usize {
    let mut start = 0;
    while start + 1 < len && byte_at(digits, start) == 0 {
        start += 1;
    }
    start
}

/// Writes the minus sign of a value; -0 is not less than zero, so only a nonzero value with the sign bit gets one.
fn put_sign(writer: &mut Writer<'_>, bits: u64, magnitude: u64) {
    if (bits & SIGN_MASK) != 0 && magnitude != 0 {
        writer.put(b'-');
    }
}

/// Writes the `significant` digits at `start` of `rounded` with `digits` places after the point, padded with
/// leading zeros so there is at least one integer digit before the point.
fn put_fixed_digits(
    writer: &mut Writer<'_>,
    rounded: &[u8; ROUND_MAX],
    start: usize,
    significant: usize,
    digits: usize,
) {
    let total = significant.max(digits + 1);
    let pad = total - significant;
    let point_at = total - digits;
    for index in 0..total {
        if digits > 0 && index == point_at {
            writer.put(b'.');
        }
        let byte = if index < pad {
            b'0'
        } else {
            b'0' + byte_at(rounded, start + (index - pad))
        };
        writer.put(byte);
    }
}

/// `Number.prototype.toFixed(digits)` of a finite `number` with |number| < 1e21 and `digits` <= 100: writes the text into `out`, returns its length.
pub fn fixed(number: f64, digits: usize, out: &mut [u8; FORMAT_BYTES]) -> usize {
    let mut writer = Writer::new(out);
    let bits = number.to_bits();
    let magnitude = bits & !SIGN_MASK;
    put_sign(&mut writer, bits, magnitude);

    let value = if magnitude == 0 {
        Exact {
            digits: [0u8; DIGITS_MAX],
            len: 0,
            scale: 0,
        }
    } else {
        exact_decimal(magnitude)
    };
    // n = round(x * 10^digits): the digits of x shifted by `digits` places.
    let kept = value.len as i64 + digits as i64 - value.scale;
    let mut rounded = [0u8; ROUND_MAX];
    let rlen = round_leading(&value, kept, &mut rounded);
    let start = first_nonzero(&rounded, rlen);
    put_fixed_digits(&mut writer, &rounded, start, rlen - start, digits);
    writer.finish()
}

/// Writes `0` (and `.` with `digits - 1` further zeros when `digits` is above one): the text of a zero precision.
fn put_zero_precision(writer: &mut Writer<'_>, digits: usize) {
    writer.put(b'0');
    if digits > 1 {
        writer.put(b'.');
        for _ in 1..digits {
            writer.put(b'0');
        }
    }
}

/// Writes the exponential form `d.ddd e+x` of `significant` rounded digits with `digits` of precision.
fn put_exponential_form(
    writer: &mut Writer<'_>,
    rounded: &[u8; ROUND_MAX],
    significant: usize,
    exponent: i64,
    digits: usize,
) {
    let count = significant.max(1);
    let mut ascii = [0u8; ROUND_MAX];
    for (index, slot) in ascii.iter_mut().enumerate().take(count) {
        *slot = b'0' + byte_at(rounded, index);
    }
    let text = ascii.get(..count).unwrap_or_default();
    put_exponential(text, digits > 1, exponent, &mut |bytes| bytes.iter().for_each(|&byte| writer.put(byte)));
}

/// Writes the exponential form `d.ddd e+x` of the ASCII `digits`: the first digit, then the rest after a point when
/// `dot` is set, then `e`, the sign of `exponent` and its decimal digits.
pub fn put_exponential(digits: &[u8], dot: bool, exponent: i64, put: &mut impl FnMut(&[u8])) {
    put(digits.get(..1).unwrap_or_default());
    if dot {
        put(b".");
        put(digits.get(1..).unwrap_or_default());
    }
    put(if exponent < 0 { b"e-" } else { b"e+" });
    let mut buf = [0u8; U64_DECIMAL_MAX];
    put(decimal_ascii(exponent.unsigned_abs(), &mut buf));
}

/// The decimal digits of `value` as ASCII, without leading zeros: the tail of `buf` that holds them.
fn decimal_ascii(value: u64, buf: &mut [u8; U64_DECIMAL_MAX]) -> &[u8] {
    let mut rest = value;
    let mut start = buf.len();
    loop {
        start = start.saturating_sub(1);
        if let Some(slot) = buf.get_mut(start) {
            *slot = b'0' + (rest % u64::from(DECIMAL)) as u8;
        }
        rest /= u64::from(DECIMAL);
        if rest == 0 {
            break;
        }
    }
    buf.get(start..).unwrap_or_default()
}

/// Writes the `significant` rounded digits with the point after the first `exponent + 1` of them (`exponent` >= 0).
fn put_digits_with_point(
    writer: &mut Writer<'_>,
    rounded: &[u8; ROUND_MAX],
    significant: usize,
    exponent: i64,
) {
    let integer_digits = exponent as usize + 1;
    for index in 0..significant {
        if index == integer_digits {
            writer.put(b'.');
        }
        writer.put(b'0' + byte_at(rounded, index));
    }
}

/// Writes a value below one as `0.` followed by its leading zeros and then its rounded digits.
fn put_leading_zeros_fraction(
    writer: &mut Writer<'_>,
    rounded: &[u8; ROUND_MAX],
    significant: usize,
    exponent: i64,
) {
    writer.put(b'0');
    writer.put(b'.');
    for _ in 0..(-exponent - 1) {
        writer.put(b'0');
    }
    for index in 0..significant {
        writer.put(b'0' + byte_at(rounded, index));
    }
}

/// `Number.prototype.toPrecision(digits)` of a finite `number` with 1 <= `digits` <= 100: writes the text into `out`, returns its length.
pub fn precision(number: f64, digits: usize, out: &mut [u8; FORMAT_BYTES]) -> usize {
    let digits = digits.clamp(1, MAX_PRECISION);
    let mut writer = Writer::new(out);
    let bits = number.to_bits();
    let magnitude = bits & !SIGN_MASK;
    put_sign(&mut writer, bits, magnitude);
    if magnitude == 0 {
        put_zero_precision(&mut writer, digits);
        return writer.finish();
    }

    let value = exact_decimal(magnitude);
    // Exponent of the leading digit; keeping `digits` digits rounds the rest half up.
    let mut exponent = value.len as i64 - 1 - value.scale;
    let mut rounded = [0u8; ROUND_MAX];
    let mut len = round_leading(&value, digits as i64, &mut rounded);
    if len > digits {
        // Rounding carried into a new digit: n is 10^(digits-1) and e grows by one.
        len = digits;
        exponent += 1;
    }
    let significant = len;

    let exponential = exponent < MIN_FIXED_EXPONENT || exponent >= digits as i64;
    if exponential {
        put_exponential_form(&mut writer, &rounded, significant, exponent, digits);
    } else if exponent >= 0 {
        put_digits_with_point(&mut writer, &rounded, significant, exponent);
    } else {
        put_leading_zeros_fraction(&mut writer, &rounded, significant, exponent);
    }
    writer.finish()
}
