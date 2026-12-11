//! Number::toString(10) (ECMA-262 6.1.6.1.20): the shortest round-trip decimal digits of a
//! double, laid out by the magnitude of their decimal point.

/// Number::toString writes `0.` and zeros for a decimal point after this position, below 10^-6 (step 8's
/// `-6 < n`); `short_decimal` tries no smaller value.
const MIN_FIXED_POINT_POSITION: i32 = -6;
/// Below 2^53 every integer is a double, so its shortest round-trip digits are exactly its
/// decimal digits, which an integer formatter writes directly.
pub(crate) const EXACT_INTEGER_MAGNITUDE: f64 = (1u64 << f64::MANTISSA_DIGITS) as f64;

/// `value` as Number::toString(10) writes it.
pub(crate) fn format(value: f64) -> String {
    let mut text = Vec::new();
    write(value, &mut text);
    // SAFETY: `write` appends ASCII only.
    unsafe { String::from_utf8_unchecked(text) }
}

/// Where `write` appends its ASCII bytes: a growing text, or a buffer on the stack.
pub(crate) trait Output {
    fn push(&mut self, byte: u8);
    fn extend_from_slice(&mut self, bytes: &[u8]);
}

impl Output for Vec<u8> {
    #[inline(always)]
    fn push(&mut self, byte: u8) {
        Vec::push(self, byte);
    }
    #[inline(always)]
    fn extend_from_slice(&mut self, bytes: &[u8]) {
        self.append_bytes(bytes);
    }
}

impl<const N: usize> Output for smallvec::SmallVec<[u8; N]> {
    #[inline(always)]
    fn push(&mut self, byte: u8) {
        smallvec::SmallVec::push(self, byte);
    }
    #[inline(always)]
    fn extend_from_slice(&mut self, bytes: &[u8]) {
        self.append_bytes(bytes);
    }
}

impl<const N: usize> AppendBytes for smallvec::SmallVec<[u8; N]> {
    /// One reservation and a short copy: SmallVec's own `extend_from_slice` inserts as at any
    /// index.
    #[inline(always)]
    fn append_bytes(&mut self, bytes: &[u8]) {
        self.reserve(bytes.len());
        // SAFETY: the reservation holds `bytes.len()` bytes past the length, which `bytes`
        // does not alias.
        unsafe {
            copy_short(bytes, self.as_mut_ptr().add(self.len()));
            self.set_len(self.len() + bytes.len());
        }
    }
}

/// Appending bytes where the std call (`Vec::extend_from_slice`) is shared across codegen
/// units and so runs out of line: the copy into spare capacity is written here, and only
/// growth calls out.
pub(crate) trait AppendBytes {
    fn append_bytes(&mut self, bytes: &[u8]);
}

impl AppendBytes for Vec<u8> {
    #[inline(always)]
    fn append_bytes(&mut self, bytes: &[u8]) {
        if self.capacity() - self.len() < bytes.len() {
            self.reserve(bytes.len());
        }
        // SAFETY: the spare capacity holds `bytes.len()` bytes, which `bytes` does not alias.
        unsafe {
            copy_short(bytes, self.as_mut_ptr().add(self.len()));
            self.set_len(self.len() + bytes.len());
        }
    }
}

/// Copies `bytes` to `to` as `copy_nonoverlapping` does, a short run (a key, a number, a
/// literal) inline: two overlapping word moves rather than a `memcpy` call, whose entry and
/// size dispatch cost more than such a copy.
///
/// # Safety
/// `to` is valid for `bytes.len()` writes and does not alias `bytes`.
/// The word sizes `copy_short` moves a short run in.
const WIDE_WORD: usize = size_of::<u64>();
const NARROW_WORD: usize = size_of::<u32>();
/// The longest run `copy_short` moves without `memcpy`: two overlapping wide words.
const SHORT_RUN: usize = 2 * WIDE_WORD;

#[inline(always)]
pub(crate) unsafe fn copy_short(bytes: &[u8], to: *mut u8) {
    let (from, len) = (bytes.as_ptr(), bytes.len());
    // SAFETY: every read is within `bytes` and every write within `to`'s `len` bytes; the
    // overlapping moves write the same bytes twice.
    unsafe {
        match len {
            WIDE_WORD..=SHORT_RUN => {
                let (head, tail) = (
                    from.cast::<u64>().read_unaligned(),
                    from.add(len - WIDE_WORD).cast::<u64>().read_unaligned(),
                );
                to.cast::<u64>().write_unaligned(head);
                to.add(len - WIDE_WORD).cast::<u64>().write_unaligned(tail);
            }
            NARROW_WORD..WIDE_WORD => {
                let (head, tail) = (
                    from.cast::<u32>().read_unaligned(),
                    from.add(len - NARROW_WORD).cast::<u32>().read_unaligned(),
                );
                to.cast::<u32>().write_unaligned(head);
                to.add(len - NARROW_WORD)
                    .cast::<u32>()
                    .write_unaligned(tail);
            }
            0..NARROW_WORD => {
                for index in 0..len {
                    to.add(index).write(from.add(index).read());
                }
            }
            _ => std::ptr::copy_nonoverlapping(from, to, len),
        }
    }
}

/// Every Number::toString(10) text fits: at most 21 integer digits or 17 significant ones,
/// with a sign, a point and an exponent or leading zeros.
const SHORT_TEXT_CAPACITY: usize = 32;

/// Short ASCII text written on the stack: a Number's text, or a key joined from short parts.
#[derive(Clone, Copy)]
pub(crate) struct Short {
    bytes: [u8; SHORT_TEXT_CAPACITY],
    len: usize,
}

impl Short {
    pub(crate) const fn new() -> Self {
        Self {
            bytes: [0; SHORT_TEXT_CAPACITY],
            len: 0,
        }
    }
    /// Appends `bytes` when they fit; `None` leaves the text as it was.
    pub(crate) fn try_extend(&mut self, bytes: &[u8]) -> Option<()> {
        let end = self
            .len
            .checked_add(bytes.len())
            .filter(|end| *end <= SHORT_TEXT_CAPACITY)?;
        self.bytes[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Some(())
    }
    pub(crate) fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl std::ops::Deref for Short {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl Output for Short {
    fn push(&mut self, byte: u8) {
        self.bytes[self.len] = byte;
        self.len += 1;
    }
    fn extend_from_slice(&mut self, bytes: &[u8]) {
        self.try_extend(bytes)
            .expect("a Number's text fits `SHORT_TEXT_CAPACITY`");
    }
}

pub(crate) fn write(value: f64, out: &mut impl Output) {
    if value.is_nan() {
        out.extend_from_slice(b"NaN");
        return;
    }
    if value == 0.0 {
        out.push(b'0');
        return;
    }
    if value.is_sign_negative() {
        out.push(b'-');
    }
    if value.is_infinite() {
        out.extend_from_slice(b"Infinity");
        return;
    }
    let magnitude = value.abs();
    if magnitude < EXACT_INTEGER_MAGNITUDE && magnitude.fract() == 0.0 {
        out.extend_from_slice(itoa::Buffer::new().format(magnitude as u64).as_bytes());
        return;
    }
    if let Some((digits, fraction_digits)) = short_decimal(magnitude) {
        let mut buffer = itoa::Buffer::new();
        let digits = buffer.format(digits).as_bytes();
        lay_out(digits, digits.len() as i32 - fraction_digits, out);
        return;
    }
    let mut shortest = ryu::Buffer::new();
    let text = shortest.format_finite(magnitude);
    // Ryu writes positional notation for a decimal point position in (-5, 16], within
    // Number::toString's (-6, 21], and then the same text, but for the `.0` it gives an
    // integer.
    if (POSITIONAL_RYU_MIN..POSITIONAL_RYU_MAX).contains(&magnitude) || !text.contains('e') {
        out.extend_from_slice(text.strip_suffix(".0").unwrap_or(text).as_bytes());
        return;
    }
    let (digits, point) = decimal_digits(text);
    lay_out(&digits, point, out);
}

/// Ryu writes positional text for every magnitude in this range (its decimal point position
/// is within (-5, 16] there), so the text needs no search for an exponent.
const POSITIONAL_RYU_MIN: f64 = 1e-4;
const POSITIONAL_RYU_MAX: f64 = 1e15;

/// Powers of ten a double holds exactly, for scaling to a few fraction digits.
const EXACT_POWERS_OF_TEN: [f64; 18] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17,
];
/// Below this, `round(x * 10^j)` recovers any integer `m` with `m / 10^j` rounding to `x`:
/// the two roundings move the product by under two of its ulps, which stay below one half.
/// The most fraction digits `short_decimal` tries before Ryu writes the value.
const SHORT_FRACTION_DIGITS: usize = 4;
const RECOVERABLE_DIGITS_MAGNITUDE: f64 = (1u64 << (f64::MANTISSA_DIGITS - 2)) as f64;

/// The shortest round-trip digits of a positive non-integer `magnitude` at a fixed-point
/// position, as an integer `m` and its count of fraction digits `j` (value = m / 10^j), found
/// by trying fraction digit counts in order: the first `m / 10^j` that rounds back to the
/// value is the shortest, and the spacing of `10^-j` past two ulps leaves it unique. `None`
/// for a value outside fixed-point layout or one needing more digits, which Ryu then writes.
fn short_decimal(magnitude: f64) -> Option<(u64, i32)> {
    if magnitude < EXACT_POWERS_OF_TEN[(-MIN_FIXED_POINT_POSITION) as usize].recip() {
        return None;
    }
    // Each count tried costs a multiply, a round and a divide, so only the few counts whose
    // decimals are common are tried; Ryu writes longer ones for less than trying them all.
    for (fraction_digits, &scale) in EXACT_POWERS_OF_TEN
        .iter()
        .enumerate()
        .take(SHORT_FRACTION_DIGITS + 1)
        .skip(1)
    {
        let scaled = (magnitude * scale).round();
        if scaled >= RECOVERABLE_DIGITS_MAGNITUDE {
            return None;
        }
        if scaled / scale == magnitude {
            return Some((scaled as u64, fraction_digits as i32));
        }
    }
    None
}

/// The significant digits of Ryu's shortest round-trip text for a positive double, without
/// leading or trailing zeros, and the position of the decimal point relative to the first
/// of them: the `k` digits `s` and the `n` of Number::toString, value = 0.s × 10^n.
fn decimal_digits(text: &str) -> (smallvec::SmallVec<[u8; 24]>, i32) {
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().expect("Ryu exponent")),
        None => (text, 0),
    };
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut point = integer.len() as i32 + exponent;
    let mut digits: smallvec::SmallVec<[u8; 24]> =
        integer.bytes().chain(fraction.bytes()).collect();
    let leading = digits.iter().take_while(|&&digit| digit == b'0').count();
    digits.drain(..leading);
    point -= leading as i32;
    while digits.last() == Some(&b'0') {
        digits.pop();
    }
    (digits, point)
}

/// The shortest digits of the finite nonzero `value`'s magnitude, their count and the point's position, as
/// `number_shortest::shortest` gives them (`image_digits_match_ryu`), by Ryu: a residual image run in this process
/// formats its Numbers with them, as the VM does, where a strict image links no crate and runs the exact algorithm.
pub fn shortest_digits(value: f64) -> ([u8; crate::number_shortest::DIGITS], usize, i32) {
    let mut buffer = ryu::Buffer::new();
    let (digits, point) = decimal_digits(buffer.format_finite(value.abs()));
    let mut shortest = [0; crate::number_shortest::DIGITS];
    shortest[..digits.len()].copy_from_slice(&digits);
    (shortest, digits.len(), point)
}

/// Steps 6-10 of Number::toString for digits `s` and point position `n` (`number_shortest::lay_out`).
fn lay_out(digits: &[u8], point: i32, out: &mut impl Output) {
    crate::number_shortest::lay_out(digits, point, &mut |piece: &[u8]| {
        out.extend_from_slice(piece)
    });
}

#[cfg(test)]
mod tests {
    use super::format;

    /// The layout core's float formatting gives, which this module replaced: its digits are
    /// also the shortest round-trip digits.
    fn reference(value: f64) -> String {
        use crate::number_to_string::EXACT_INTEGER_MAGNITUDE;
        if value.is_nan() {
            return "NaN".into();
        }
        if value.is_infinite() {
            return if value < 0.0 { "-Infinity" } else { "Infinity" }.into();
        }
        if value == 0.0 {
            return "0".into();
        }
        let magnitude = value.abs();
        if magnitude < EXACT_INTEGER_MAGNITUDE && value.fract() == 0.0 {
            return (value as i64).to_string();
        }
        if !(1e-6..1e21).contains(&magnitude) {
            let scientific = format!("{value:e}");
            let (mantissa, exponent) = scientific.split_once('e').unwrap();
            let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
            let exponent = exponent.parse::<i32>().unwrap();
            return format!("{mantissa}e{exponent:+}");
        }
        value.to_string()
    }

    #[test]
    fn layout_matches_number_to_string() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-1.5, "-1.5"),
            (0.1, "0.1"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (123456789012345680000.0, "123456789012345680000"),
            (1e-6, "0.000001"),
            (1e-7, "1e-7"),
            (1.5e-7, "1.5e-7"),
            (-2.5e30, "-2.5e+30"),
            (f64::MAX, "1.7976931348623157e+308"),
            (f64::MIN_POSITIVE, "2.2250738585072014e-308"),
            (5e-324, "5e-324"),
            (f64::NAN, "NaN"),
            (f64::NEG_INFINITY, "-Infinity"),
            (9007199254740993.0, "9007199254740992"),
            (0.000123, "0.000123"),
        ] {
            assert_eq!(format(value), text, "{value:e}");
        }
    }

    /// The significant digits of a Number::toString text, without sign, point or exponent.
    fn significant_digits(text: &str) -> usize {
        let mantissa = text.split('e').next().unwrap();
        mantissa
            .bytes()
            .filter(u8::is_ascii_digit)
            .skip_while(|&digit| digit == b'0')
            .count()
            - mantissa
                .bytes()
                .rev()
                .take_while(|&byte| byte == b'0')
                .count()
    }

    #[test]
    fn digits_round_trip_as_shortly_as_the_previous_formatter() {
        // A fixed linear congruential walk over the bit space, plus each power of ten. Core's
        // formatter rounds a tie between two shortest candidates away from even (0x4302f5a940e27caa
        // is 667082108456853.25: it wrote ...853.3, Number::toString and V8 write ...853.2), so
        // the texts are compared by round trip and digit count rather than byte for byte.
        let mut bits: u64 = 0x9E37_79B9_7F4A_7C15;
        let powers =
            (-330..=310).map(|exponent: i32| format!("1e{exponent}").parse::<f64>().unwrap());
        let walk = std::iter::repeat_with(|| {
            bits = bits
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            f64::from_bits(bits)
        });
        for value in walk.take(200_000).chain(powers) {
            let (text, previous) = (format(value), reference(value));
            if value.is_finite() {
                assert_eq!(text.parse::<f64>().unwrap(), value, "{value:e}: {text}");
            }
            assert!(
                text == previous || significant_digits(&text) == significant_digits(&previous),
                "{value:e}: {text} vs {previous}"
            );
        }
        assert_eq!(
            format(f64::from_bits(0x4302_f5a9_40e2_7caa)),
            "667082108456853.2"
        );
    }

    /// The AOT image's digits (`number_shortest::shortest`, which links no crate) are Ryu's for every binary64:
    /// random bit patterns over the whole exponent range, subnormals and powers of two included.
    #[test]
    fn image_digits_match_ryu() {
        let mut bits: u64 = 0x9E37_79B9_7F4A_7C15;
        for round in 0..400_000u64 {
            bits = bits
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let pattern = match round % 4 {
                0 => bits,
                1 => bits & 0x000F_FFFF_FFFF_FFFF,
                2 => bits & 0x7FF0_0000_0000_0000,
                _ => (bits & 0x7FF0_0000_0000_0000) | 1,
            };
            let value = f64::from_bits(pattern & !(1 << 63));
            if !value.is_finite() || value == 0.0 {
                continue;
            }
            let (digits, count, point) = crate::number_shortest::shortest(value);
            let mut buffer = ryu::Buffer::new();
            let (expected, expected_point) = super::decimal_digits(buffer.format_finite(value));
            assert_eq!(
                (&digits[..count], point),
                (&expected[..], expected_point),
                "{value:e}"
            );
        }
    }

    #[test]
    fn short_decimals_match_ryu() {
        // Few-digit decimals at every scale the fixed-point fast path takes, and their
        // neighbouring doubles, which need the longest digits.
        let mut bits: u64 = 0x2545_F491_4F6C_DD1D;
        for _ in 0..300_000 {
            bits = bits
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let digits = (bits >> 11) % 10u64.pow((bits % 17) as u32 + 1);
            let scale = 10f64.powi(((bits >> 5) % 24) as i32 - 8);
            let value = digits as f64 / scale;
            for value in [
                value,
                f64::from_bits(value.to_bits() + 1),
                f64::from_bits(value.to_bits().saturating_sub(1)),
            ] {
                if !(1e-6..1e21).contains(&value) || value.fract() == 0.0 {
                    continue;
                }
                let mut buffer = ryu::Buffer::new();
                let shortest = buffer.format_finite(value);
                if !shortest.contains('e') {
                    assert_eq!(
                        format(value),
                        shortest.strip_suffix(".0").unwrap_or(shortest),
                        "{value:e}"
                    );
                }
            }
        }
    }
}
