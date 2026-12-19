//! The printf conversions of numbers (`d i u o x X`, `a A e E f g G`) with C's flags, width and
//! precision, written once here for `tostring` (`%.14g`) and `string.format` alike.

const DEFAULT_PRECISION: usize = 6;
/// A printf exponent has at least this many digits.
const EXPONENT_DIGITS: usize = 2;
/// `%g` switches to exponent form below this exponent (`-4`) or at the precision and above.
const GENERAL_MIN_EXPONENT: i32 = -4;
/// `%g` with precision 0 means precision 1.
const MIN_GENERAL_DIGITS: usize = 1;
const F64_FRACTION_BITS: u32 = 52;
const F64_FRACTION_MASK: u64 = (1 << F64_FRACTION_BITS) - 1;
const F64_EXPONENT_MASK: u64 = 0x7FF;
const F64_EXPONENT_BIAS: i32 = 1023;
/// The exponent of a subnormal double, which has no hidden leading one.
const SUBNORMAL_EXPONENT: i32 = -1022;
const HEX_DIGIT_BITS: u32 = 4;
const HEX_DIGIT_MASK: u64 = 0xF;
/// The fraction of a double is this many hex digits.
const HEX_FRACTION_DIGITS: usize = F64_FRACTION_BITS as usize / HEX_DIGIT_BITS as usize;
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// The flags, width and precision of one printf conversion.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spec {
    pub minus: bool,
    pub plus: bool,
    pub space: bool,
    pub hash: bool,
    pub zero: bool,
    pub width: usize,
    pub precision: Option<usize>,
}

/// A printf integer conversion (`d i u o x X`) of `i`.
pub fn integer(i: i64, conv: u8, spec: &Spec) -> Vec<u8> {
    let signed = matches!(conv, b'd' | b'i');
    let magnitude = if signed { i.unsigned_abs() } else { i as u64 };
    let sign: &[u8] = if signed { signed_sign(i < 0, spec) } else { b"" };
    let prefix: &[u8] = match conv {
        b'x' if spec.hash && i != 0 => b"0x",
        b'X' if spec.hash && i != 0 => b"0X",
        _ => b"",
    };
    let mut digits = match conv {
        b'o' => format!("{magnitude:o}"),
        b'x' => format!("{magnitude:x}"),
        b'X' => format!("{magnitude:X}"),
        _ => magnitude.to_string(),
    };
    digits = match spec.precision {
        Some(0) if magnitude == 0 => String::new(),
        Some(p) => format!("{digits:0>p$}"),
        None => digits,
    };
    if conv == b'o' && spec.hash && !digits.starts_with('0') {
        digits.insert(0, '0');
    }
    let mut head = sign.to_vec();
    head.extend_from_slice(prefix);
    pad(&head, digits.as_bytes(), spec, spec.precision.is_none())
}

fn signed_sign(negative: bool, spec: &Spec) -> &'static [u8] {
    match (negative, spec.plus, spec.space) {
        (true, _, _) => b"-",
        (false, true, _) => b"+",
        (false, false, true) => b" ",
        _ => b"",
    }
}

/// A printf float conversion (`a A e E f g G`) of `f`. A NaN prints as `-nan`: the sign of the
/// NaN that x86 arithmetic makes (`0/0`), which the canonical NaN of a value does not keep.
pub fn float(f: f64, conv: u8, spec: &Spec) -> Vec<u8> {
    let upper = conv.is_ascii_uppercase();
    let negative = f.is_nan() || f.is_sign_negative();
    let sign = signed_sign(negative, spec);
    let mag = f.abs();
    if !mag.is_finite() {
        let text = if mag.is_nan() { "nan" } else { "inf" };
        let body = if upper { text.to_ascii_uppercase() } else { text.to_string() };
        return pad(sign, body.as_bytes(), spec, false);
    }
    let precision = spec.precision.unwrap_or(DEFAULT_PRECISION);
    let (prefix, body) = match conv.to_ascii_lowercase() {
        b'f' => ("", fixed(mag, precision, spec.hash)),
        b'e' => {
            let (mantissa, exp) = scientific(mag, precision, spec.hash);
            ("", format!("{mantissa}{}", exponent_suffix(exp)))
        }
        b'g' => ("", general(mag, precision, spec.hash)),
        _ => ("0x", hex_float(mag, spec.precision, spec.hash)),
    };
    let (prefix, body) = if upper { (prefix.to_ascii_uppercase(), body.to_ascii_uppercase()) } else { (prefix.to_string(), body) };
    let mut head = sign.to_vec();
    head.extend_from_slice(prefix.as_bytes());
    pad(&head, body.as_bytes(), spec, true)
}

/// Pads `body` to the width after `sign` (which includes any `0x`): left-justified with `-`,
/// zero-filled with `0` when `zero_ok`, else space-filled on the left.
fn pad(sign: &[u8], body: &[u8], spec: &Spec, zero_ok: bool) -> Vec<u8> {
    let fill = spec.width.saturating_sub(sign.len() + body.len());
    let mut out = Vec::with_capacity(sign.len() + body.len() + fill);
    if spec.minus {
        out.extend_from_slice(sign);
        out.extend_from_slice(body);
        out.resize(out.len() + fill, b' ');
    } else if spec.zero && zero_ok {
        out.extend_from_slice(sign);
        out.resize(out.len() + fill, b'0');
        out.extend_from_slice(body);
    } else {
        out.resize(fill, b' ');
        out.extend_from_slice(sign);
        out.extend_from_slice(body);
    }
    out
}

fn fixed(mag: f64, precision: usize, hash: bool) -> String {
    let mut s = format!("{mag:.precision$}");
    if hash && precision == 0 {
        s.push('.');
    }
    s
}

/// `%e` of a finite non-negative `mag`: the mantissa text and the decimal exponent.
fn scientific(mag: f64, precision: usize, hash: bool) -> (String, i32) {
    let text = format!("{mag:.precision$e}");
    let (mantissa, exp) = text.split_once('e').unwrap_or((text.as_str(), "0"));
    let mut mantissa = mantissa.to_string();
    if hash && precision == 0 {
        mantissa.push('.');
    }
    (mantissa, exp.parse().unwrap_or(0))
}

/// The `e+05` a C exponent prints: a sign and at least `EXPONENT_DIGITS` digits.
fn exponent_suffix(exp: i32) -> String {
    format!("e{exp:+0width$}", width = EXPONENT_DIGITS + 1)
}

/// `%g` of a finite non-negative `mag`: the shorter of the `%e` and `%f` forms at `precision`
/// significant digits, trailing zeros removed unless `hash`.
fn general(mag: f64, precision: usize, hash: bool) -> String {
    let digits = precision.max(MIN_GENERAL_DIGITS);
    let (mantissa, exp) = scientific(mag, digits - 1, false);
    if exp < GENERAL_MIN_EXPONENT || exp >= digits as i32 {
        let m = if hash { mantissa } else { strip_zeros(mantissa) };
        format!("{m}{}", exponent_suffix(exp))
    } else {
        let text = fixed(mag, (digits as i32 - 1 - exp) as usize, hash);
        if hash { text } else { strip_zeros(text) }
    }
}

/// Drops trailing zeros after a decimal point, and the point itself when nothing follows.
fn strip_zeros(s: String) -> String {
    if !s.contains('.') {
        return s;
    }
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `%a` of a finite non-negative `mag`, without its `0x`: the leading digit, then the fraction
/// in hex and a binary exponent. With no precision the fraction is shortened to its exact digits;
/// with one it is rounded half-to-even.
fn hex_float(mag: f64, precision: Option<usize>, hash: bool) -> String {
    let bits = mag.to_bits();
    let biased = ((bits >> F64_FRACTION_BITS) & F64_EXPONENT_MASK) as i32;
    let fraction = bits & F64_FRACTION_MASK;
    let (lead, exp) = match (mag == 0.0, biased) {
        (true, _) => (0, 0),
        (false, 0) => (0, SUBNORMAL_EXPONENT),
        _ => (1, biased - F64_EXPONENT_BIAS),
    };
    let (lead, digits) = match precision {
        None => (lead, hex_digits(fraction, HEX_FRACTION_DIGITS, true)),
        Some(p) => round_hex(lead, fraction, p),
    };
    let point = if digits.is_empty() && !hash { "" } else { "." };
    format!("{}{point}{digits}p{exp:+}", HEX_DIGITS[lead as usize] as char)
}

/// The leading digit and `precision` hex digits of `lead.fraction`, rounded half-to-even.
fn round_hex(lead: u64, fraction: u64, precision: usize) -> (u64, String) {
    if precision >= HEX_FRACTION_DIGITS {
        let extra = (precision - HEX_FRACTION_DIGITS) as u32 * HEX_DIGIT_BITS;
        return (lead, hex_digits(fraction << extra, precision, false));
    }
    let full = (lead << F64_FRACTION_BITS) | fraction;
    let shift = (HEX_FRACTION_DIGITS - precision) as u32 * HEX_DIGIT_BITS;
    let mut q = full >> shift;
    let rem = full & ((1 << shift) - 1);
    let half = 1 << (shift - 1);
    if rem > half || (rem == half && q & 1 == 1) {
        q += 1;
    }
    let frac_bits = precision as u32 * HEX_DIGIT_BITS;
    (q >> frac_bits, hex_digits(q & ((1 << frac_bits) - 1), precision, false))
}

/// `count` hex digits of `value`, top digit first; `trim` drops trailing zeros.
fn hex_digits(value: u64, count: usize, trim: bool) -> String {
    let out: String = (0..count)
        .rev()
        .map(|d| HEX_DIGITS[((value >> (d as u32 * HEX_DIGIT_BITS)) & HEX_DIGIT_MASK) as usize] as char)
        .collect();
    if trim { out.trim_end_matches('0').to_string() } else { out }
}
