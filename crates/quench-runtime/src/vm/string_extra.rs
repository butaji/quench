const LEADING_SURROGATE_BASE: u32 = 0xd800;
const TRAILING_SURROGATE_BASE: u32 = 0xdc00;
const SURROGATE_OFFSET_MASK: u32 = 0x3ff;
const SURROGATE_OFFSET_BITS: u32 = 10;
const SURROGATE_CODE_POINT_OFFSET: u32 = 0x10000;
const LEADING_SURROGATES: std::ops::RangeInclusive<u16> =
    LEADING_SURROGATE_BASE as u16..=(LEADING_SURROGATE_BASE + SURROGATE_OFFSET_MASK) as u16;
const TRAILING_SURROGATES: std::ops::RangeInclusive<u16> =
    TRAILING_SURROGATE_BASE as u16..=(TRAILING_SURROGATE_BASE + SURROGATE_OFFSET_MASK) as u16;
const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
const HEX_NIBBLE_MASK: u8 = 0x0f;
const ESCAPE_ASCII_MAX: u16 = 0x7f;
const ESCAPE_LATIN1_MAX: u16 = 0xff;
const ESCAPE_WIDE_MARKER: u16 = b'u' as u16;
const ESCAPE_BYTE_HEX_DIGITS: usize = 2;
const ESCAPE_WIDE_HEX_DIGITS: usize = 4;
use super::number_parse::{radix_digit_run, radix_digits_value, split_sign, trim_leading_space};
use crate::units::{DECIMAL_RADIX, HEXADECIMAL_RADIX};
/// Bits one hex digit spells.
const HEX_DIGIT_BITS: u32 = HEXADECIMAL_RADIX.ilog2();
/// A URI escape is `%` and two hex digits.
const URI_ESCAPE_LEN: usize = 1 + ESCAPE_BYTE_HEX_DIGITS;
/// Offset of a `%XX` escape's low hex digit.
const URI_LOW_DIGIT_OFFSET: usize = URI_ESCAPE_LEN - 1;
/// The `%u` that opens a wide `%uXXXX` escape.
const WIDE_ESCAPE_PREFIX_LENGTH: usize = 2;
/// The longest UTF-8 sequence.
const UTF8_MAX_WIDTH: usize = 4;
/// The shortest UTF-8 sequence that is not one ASCII byte.
const UTF8_MIN_MULTIBYTE_WIDTH: usize = 2;
const URI_RESERVED: &[u8] = b";/?:@&=+$,#";
const URI_UNESCAPED: &[u8] = b"-_.!~*'()";
const ESCAPE_UNESCAPED: &[u8] = b"@*_+-./";
/// The code units of a surrogate pair, which decode to one code point.
const CODE_POINT_PAIR_UNITS: usize = 2;

fn hex_digit(unit: u16) -> Option<u8> {
    let digit = char::from_u32(u32::from(unit))?.to_digit(HEXADECIMAL_RADIX)?;
    u8::try_from(digit).ok()
}

fn append_escape_hex(output: &mut String, value: u16, digit_count: usize) {
    for shift in (0..digit_count).rev() {
        let digit =
            ((value >> (shift as u32 * HEX_DIGIT_BITS)) & u16::from(HEX_NIBBLE_MASK)) as usize;
        output.push(HEX_DIGITS[digit] as char);
    }
}

pub(super) fn escape(value: &super::wtf16::JsString) -> String {
    let mut output = String::with_capacity(value.units().len());
    for unit in value.units().iter() {
        if unit <= ESCAPE_ASCII_MAX
            && ((unit as u8).is_ascii_alphanumeric() || ESCAPE_UNESCAPED.contains(&(unit as u8)))
        {
            output.push(unit as u8 as char);
        } else {
            output.push('%');
            let digit_count = if unit <= ESCAPE_LATIN1_MAX {
                ESCAPE_BYTE_HEX_DIGITS
            } else {
                output.push(ESCAPE_WIDE_MARKER as u8 as char);
                ESCAPE_WIDE_HEX_DIGITS
            };
            append_escape_hex(&mut output, unit, digit_count);
        }
    }
    output
}

pub(super) fn unescape(value: &super::wtf16::JsString) -> super::wtf16::JsString {
    let wide = value.units().wide();
    let units: &[u16] = &wide;
    let mut output = Vec::with_capacity(units.len());
    let mut index = 0;
    while index < units.len() {
        if units[index] == b'%' as u16
            && let Some(escaped) = unescape_escape(units, index)
        {
            let (unit, width) = escaped;
            output.push(unit);
            index += width;
            continue;
        }
        output.push(units[index]);
        index += 1;
    }
    super::wtf16::JsString::from_units(&output)
}

fn unescape_escape(units: &[u16], index: usize) -> Option<(u16, usize)> {
    if units.get(index + 1) == Some(&ESCAPE_WIDE_MARKER) {
        let digits_start = index + WIDE_ESCAPE_PREFIX_LENGTH;
        let digits = units.get(digits_start..digits_start + ESCAPE_WIDE_HEX_DIGITS)?;
        let unit = digits.iter().try_fold(0_u16, |value, digit| {
            Some((value << HEX_DIGIT_BITS) | u16::from(hex_digit(*digit)?))
        })?;
        return Some((unit, WIDE_ESCAPE_PREFIX_LENGTH + ESCAPE_WIDE_HEX_DIGITS));
    }
    let high = hex_digit(*units.get(index + 1)?)?;
    let low = hex_digit(*units.get(index + URI_LOW_DIGIT_OFFSET)?)?;
    Some((u16::from((high << HEX_DIGIT_BITS) | low), URI_ESCAPE_LEN))
}

const MALFORMED_URI_MESSAGE: &str = "URI malformed";

pub(super) fn encode_uri(
    value: &super::wtf16::JsString,
    component: bool,
) -> Result<String, &'static str> {
    let wide = value.units().wide();
    let units: &[u16] = &wide;
    let mut output = String::with_capacity(units.len());
    let mut index = 0;
    while index < units.len() {
        let (code_point, width) = code_point_at(units, index)?;
        let character = char::from_u32(code_point).ok_or(MALFORMED_URI_MESSAGE)?;
        push_encoded_character(&mut output, character, component);
        index += width;
    }
    Ok(output)
}

/// The scalar value starting at `index` and its width in code units; a surrogate pair is one value.
fn code_point_at(units: &[u16], index: usize) -> Result<(u32, usize), &'static str> {
    let unit = units[index];
    if LEADING_SURROGATES.contains(&unit) {
        let Some(&trailing) = units.get(index + 1) else {
            return Err(MALFORMED_URI_MESSAGE);
        };
        if !TRAILING_SURROGATES.contains(&trailing) {
            return Err(MALFORMED_URI_MESSAGE);
        }
        let code_point = SURROGATE_CODE_POINT_OFFSET
            + ((u32::from(unit) - LEADING_SURROGATE_BASE) << SURROGATE_OFFSET_BITS)
            + (u32::from(trailing) - TRAILING_SURROGATE_BASE);
        return Ok((code_point, CODE_POINT_PAIR_UNITS));
    }
    if TRAILING_SURROGATES.contains(&unit) {
        return Err(MALFORMED_URI_MESSAGE);
    }
    Ok((u32::from(unit), 1))
}

fn push_encoded_character(output: &mut String, character: char, component: bool) {
    let mut utf8 = [0; UTF8_MAX_WIDTH];
    for byte in character.encode_utf8(&mut utf8).as_bytes() {
        let unescaped = byte.is_ascii_alphanumeric()
            || URI_UNESCAPED.contains(byte)
            || (!component && URI_RESERVED.contains(byte));
        if unescaped {
            output.push(*byte as char);
        } else {
            output.push('%');
            output.push(HEX_DIGITS[(byte >> HEX_DIGIT_BITS) as usize] as char);
            output.push(HEX_DIGITS[(byte & HEX_NIBBLE_MASK) as usize] as char);
        }
    }
}

pub(super) fn decode_uri(
    value: &super::wtf16::JsString,
    component: bool,
) -> Result<super::wtf16::JsString, &'static str> {
    let units = value.units();
    if !units.iter().any(|unit| unit == u16::from(b'%')) {
        return Ok(value.clone());
    }
    // ASCII strings are Quench's common representation for escaped URI input; keep that loop
    // on bytes, since the general `Units` accessor branches on ASCII vs UTF-16 per code unit.
    // Decoding never expands past one UTF-16 unit per escaped input byte, so the ASCII bound
    // keeps one allocation without reserving six times the result.
    let output = match units {
        super::wtf16::Units::Ascii(bytes) => {
            let mut output = Vec::with_capacity(bytes.len().div_ceil(URI_ESCAPE_LEN));
            decode_uri_units(
                bytes.len(),
                |index| u16::from(bytes[index]),
                component,
                &mut output,
            )?;
            output
        }
        _ => {
            let mut output = Vec::with_capacity(units.len());
            decode_uri_units(units.len(), |index| units.at(index), component, &mut output)?;
            output
        }
    };
    Ok(super::wtf16::JsString::from_units(&output))
}

/// ECMAScript's `Decode` over `len` code units read through `at`: each `%XX` escape run that
/// spells one UTF-8 sequence becomes its UTF-16 units, and an escaped reserved character
/// stays escaped unless decoding a URI component.
#[inline(always)]
fn decode_uri_units(
    len: usize,
    at: impl Fn(usize) -> u16,
    component: bool,
    output: &mut Vec<u16>,
) -> Result<(), &'static str> {
    let mut index = 0;
    while index < len {
        if at(index) == u16::from(b'%') {
            index = decode_uri_escape(len, &at, component, index, output)?;
        } else {
            output.push(at(index));
            index += 1;
        }
    }
    Ok(())
}

/// Decodes the escape run that starts at `index` into `output`; answers where the run ends.
#[inline(always)]
fn decode_uri_escape(
    len: usize,
    at: &impl Fn(usize) -> u16,
    component: bool,
    index: usize,
    output: &mut Vec<u16>,
) -> Result<usize, &'static str> {
    let escaped_byte = |index: usize| -> Option<u8> {
        if index + URI_ESCAPE_LEN > len || at(index) != u16::from(b'%') {
            return None;
        }
        Some(
            hex_digit(at(index + 1))? << HEX_DIGIT_BITS
                | hex_digit(at(index + URI_LOW_DIGIT_OFFSET))?,
        )
    };
    let lead = escaped_byte(index).ok_or(MALFORMED_URI_MESSAGE)?;
    // A UTF-8 lead byte's leading ones count the sequence's bytes; an ASCII byte has none.
    let width = match lead.leading_ones() as usize {
        0 => 1,
        width @ UTF8_MIN_MULTIBYTE_WIDTH..=UTF8_MAX_WIDTH => width,
        _ => return Err(MALFORMED_URI_MESSAGE),
    };
    let escapes = index..index + width * URI_ESCAPE_LEN;
    let end = escapes.end;
    if width == 1 && !component && URI_RESERVED.contains(&lead) {
        output.extend(escapes.map(at));
        return Ok(end);
    }
    decode_escaped_sequence(width, escapes, &escaped_byte, output)?;
    Ok(end)
}

/// Decodes the `width` escaped bytes of `escapes` (each read by `escaped_byte`) as one UTF-8
/// sequence, appending its UTF-16 units to `output`.
fn decode_escaped_sequence(
    width: usize,
    escapes: std::ops::Range<usize>,
    escaped_byte: &impl Fn(usize) -> Option<u8>,
    output: &mut Vec<u16>,
) -> Result<(), &'static str> {
    let mut sequence = [0; UTF8_MAX_WIDTH];
    for (byte, escape) in sequence[..width]
        .iter_mut()
        .zip(escapes.step_by(URI_ESCAPE_LEN))
    {
        *byte = escaped_byte(escape).ok_or(MALFORMED_URI_MESSAGE)?;
    }
    // UTF-8 validity rejects overlong forms, surrogates and code points past U+10FFFF,
    // exactly the sequences `Decode` rejects.
    let decoded = std::str::from_utf8(&sequence[..width]).map_err(|_| MALFORMED_URI_MESSAGE)?;
    output.extend(decoded.encode_utf16());
    Ok(())
}

/// parseInt of `text` with `radix` (0 when absent): the integer its leading digits spell.
pub fn parse_integer(text: &str, radix: i32) -> f64 {
    let text = text.trim_start_matches(super::primitives::is_ecma_whitespace_character);
    parse_integer_bytes(text.as_bytes(), radix)
}

/// parseInt of wide or ASCII `units` with `radix`, read in place.
pub(super) fn parse_integer_units(units: super::wtf16::Units<'_>, radix: i32) -> f64 {
    super::number_parse::with_ascii_units(units, |bytes| parse_integer_bytes(bytes, radix))
}

/// The lowest radix parseInt accepts.
const MIN_PARSE_RADIX: i32 = 2;
/// The highest radix parseInt accepts.
const MAX_PARSE_RADIX: i32 = 36;
/// The length of a `0x` or `0X` prefix that parseInt strips for radix 16.
const HEX_PREFIX_LENGTH: usize = 2;

/// parseInt of ASCII `bytes` with `radix`, read in place: the sign, the radix (16 when a `0x`
/// prefix meets radix 0 or 16), then the longest run of digits valid in that radix.
pub(super) fn parse_integer_bytes(bytes: &[u8], radix: i32) -> f64 {
    let (negative, unsigned) = split_sign(trim_leading_space(bytes));
    let has_hex_prefix = unsigned.starts_with(b"0x") || unsigned.starts_with(b"0X");
    let radix = match radix {
        0 if has_hex_prefix => HEXADECIMAL_RADIX as i32,
        0 => DECIMAL_RADIX as i32,
        radix => radix,
    };
    if !(MIN_PARSE_RADIX..=MAX_PARSE_RADIX).contains(&radix) {
        return f64::NAN;
    }
    let radix = radix as u32;
    let digits = if radix == HEXADECIMAL_RADIX && has_hex_prefix {
        &unsigned[HEX_PREFIX_LENGTH..]
    } else {
        unsigned
    };
    let run = radix_digit_run(digits, radix);
    if run == 0 {
        return f64::NAN;
    }
    let value = radix_digits_value(&digits[..run], radix);
    if negative { -value } else { value }
}

/// `number_to_radix` as a string value, for a finite `number`: its text is written on the stack
/// and copied once into the string.
pub(super) fn number_to_radix_string(number: f64, radix: u32) -> super::wtf16::JsString {
    crate::number_radix::with_radix_text(number, radix, super::wtf16::JsString::from_ascii_bytes)
}
