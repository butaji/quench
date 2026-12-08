//! VM-independent byte codecs used by Node Buffer and string-decoder APIs.

use std::borrow::Cow;

/// Canonical encoding names accepted by `Buffer.isEncoding`.
pub(crate) fn canonical_encoding(name: &str) -> Option<&'static str> {
    match name.to_lowercase().as_str() {
        "utf8" | "utf-8" => Some("utf8"),
        "ucs2" | "ucs-2" | "utf16le" | "utf-16le" => Some("utf16le"),
        "latin1" | "binary" => Some("latin1"),
        "ascii" => Some("ascii"),
        "hex" => Some("hex"),
        "base64" => Some("base64"),
        "base64url" => Some("base64url"),
        _ => None,
    }
}

/// Encode a UTF-8 string to bytes under a canonical encoding.
pub(crate) fn encode_str(input: &str, encoding: &str) -> Vec<u8> {
    match encoding {
        "hex" => hex_decode(input.as_bytes()),
        "base64" | "base64url" => base64_decode(input.as_bytes()),
        "latin1" | "ascii" | "utf16le" => encode_fixed_width_units(input.encode_utf16(), encoding),
        _ => input.as_bytes().to_vec(),
    }
}

/// Encode JavaScript's original UTF-16 units without dropping lone surrogates.
pub(crate) fn encode_units(input: &[u16], encoding: &str) -> Vec<u8> {
    match encoding {
        "latin1" | "ascii" | "utf16le" => encode_fixed_width_units(input.iter().copied(), encoding),
        "base64" | "base64url" => {
            // A unit past one byte decodes as its low byte, as Node's decoder reads it.
            base64_decode_digits(input.iter().map(|unit| *unit as u8), input.len())
        }
        _ => encode_str(&String::from_utf16_lossy(input), encoding),
    }
}

/// WHATWG encodeInto: consume complete scalar values, counting original UTF-16 units.
/// A lone surrogate becomes U+FFFD; a destination never receives a partial UTF-8 sequence.
pub(crate) fn encode_utf8_into(input: &[u16], destination: &mut [u8]) -> (usize, usize) {
    let (mut read, mut written) = (0, 0);
    for scalar in char::decode_utf16(input.iter().copied()) {
        let scalar = scalar.unwrap_or(char::REPLACEMENT_CHARACTER);
        let width = scalar.len_utf8();
        if width > destination.len() - written {
            break;
        }
        scalar.encode_utf8(&mut destination[written..written + width]);
        read += scalar.len_utf16();
        written += width;
    }
    (read, written)
}

fn encode_fixed_width_units(input: impl Iterator<Item = u16>, encoding: &str) -> Vec<u8> {
    if encoding == "utf16le" {
        input.flat_map(u16::to_le_bytes).collect()
    } else {
        input.map(|unit| unit as u8).collect()
    }
}

/// Bytes decoded under a canonical encoding: text (an ASCII spelling such as Base64's, or bytes
/// that read as UTF-8 directly), or UTF-16 code units.
pub(crate) enum Decoded<'a> {
    Text(Cow<'a, str>),
    Units(Vec<u16>),
}

impl Decoded<'_> {
    /// The decoding with its text owned, past the borrow of the bytes it read.
    pub(crate) fn into_owned(self) -> Decoded<'static> {
        match self {
            Self::Text(text) => Decoded::Text(Cow::Owned(text.into_owned())),
            Self::Units(units) => Decoded::Units(units),
        }
    }

    pub(crate) fn into_units(self) -> Vec<u16> {
        match self {
            Self::Text(text) => text.encode_utf16().collect(),
            Self::Units(units) => units,
        }
    }
}

/// Decode bytes to UTF-16 code units under a canonical encoding.
pub(crate) fn decode_units(bytes: &[u8], encoding: &str) -> Vec<u16> {
    decode_units_limited(bytes, encoding, usize::MAX).expect("unbounded codec output length")
}

/// `decode_limited`'s code units.
pub(crate) fn decode_units_limited(
    bytes: &[u8],
    encoding: &str,
    maximum: usize,
) -> Option<Vec<u16>> {
    decode_limited(bytes, encoding, maximum).map(Decoded::into_units)
}

/// A hex string spells each byte as two digits.
pub(crate) const HEX_CHARACTERS_PER_BYTE: usize = 2;
/// Base64 spells each three-byte quantum as four digits.
const BASE64_BYTE_QUANTUM: usize = 3;
const BASE64_DIGIT_QUANTUM: usize = 4;
/// The bits `ascii` keeps of each byte.
const ASCII_MASK: u8 = 0x7f;

/// The decoded length in UTF-16 code units the byte count alone fixes (`None` for UTF-8).
fn fixed_decoded_length(bytes: usize, encoding: &str) -> Option<usize> {
    let remainder = bytes % BASE64_BYTE_QUANTUM;
    let complete = (bytes / BASE64_BYTE_QUANTUM).saturating_mul(BASE64_DIGIT_QUANTUM);
    match encoding {
        "latin1" | "ascii" => Some(bytes),
        "hex" => Some(bytes.saturating_mul(HEX_CHARACTERS_PER_BYTE)),
        "utf16le" => Some(bytes / std::mem::size_of::<u16>()),
        "base64" if remainder != 0 => Some(complete.saturating_add(BASE64_DIGIT_QUANTUM)),
        "base64url" if remainder != 0 => Some(complete.saturating_add(remainder + 1)),
        "base64" | "base64url" => Some(complete),
        _ => None,
    }
}

/// Decode bytes under a canonical encoding, checking the result's UTF-16 length against
/// `maximum` (the caller's runtime limit; public mutable exports are not read) before any
/// storage is allocated: `None` past it.
pub(crate) fn decode_limited<'a>(
    bytes: &'a [u8],
    encoding: &str,
    maximum: usize,
) -> Option<Decoded<'a>> {
    if fixed_decoded_length(bytes.len(), encoding).is_some_and(|length| length > maximum) {
        return None;
    }
    Some(match encoding {
        "hex" => Decoded::Text(Cow::Owned(hex::encode(bytes))),
        "base64" => Decoded::Text(Cow::Owned(base64_encode(bytes, true, false))),
        "base64url" => Decoded::Text(Cow::Owned(base64_encode(bytes, false, true))),
        "latin1" | "ascii" => single_byte_text(bytes, encoding),
        "utf16le" => Decoded::Units(
            bytes
                .as_chunks::<{ std::mem::size_of::<u16>() }>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect(),
        ),
        _ => return utf8_text(bytes, maximum),
    })
}

/// A one-byte encoding's text: ASCII bytes read as they are, others widened (`ascii` masked).
fn single_byte_text<'a>(bytes: &'a [u8], encoding: &str) -> Decoded<'a> {
    let mask = if encoding == "ascii" {
        ASCII_MASK
    } else {
        u8::MAX
    };
    match std::str::from_utf8(bytes) {
        Ok(text) if bytes.is_ascii() => Decoded::Text(Cow::Borrowed(text)),
        _ => Decoded::Units(bytes.iter().map(|byte| u16::from(byte & mask)).collect()),
    }
}

/// UTF-8 text, a malformed sequence replaced; `None` past `maximum` code units. A UTF-8 text
/// has at most one UTF-16 code unit per byte, so only a longer input is counted.
fn utf8_text(bytes: &[u8], maximum: usize) -> Option<Decoded<'_>> {
    let text = String::from_utf8_lossy(bytes);
    (bytes.len() <= maximum || text.encode_utf16().count() <= maximum)
        .then_some(Decoded::Text(text))
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn is_standard_base64_digit(byte: u8) -> bool {
    B64.contains(&byte)
}

/// Base64 encode with Node's standard and URL-safe output variants.
pub(crate) fn base64_encode(bytes: &[u8], padding: bool, url: bool) -> String {
    use base64::Engine;
    let engine = if url {
        if padding {
            base64::engine::general_purpose::URL_SAFE
        } else {
            base64::engine::general_purpose::URL_SAFE_NO_PAD
        }
    } else if padding {
        base64::engine::general_purpose::STANDARD
    } else {
        base64::engine::general_purpose::STANDARD_NO_PAD
    };
    engine.encode(bytes)
}

/// Each Base64 digit's value under either alphabet (URL-safe `-` and `_` are `+` and `/`);
/// `NOT_A_DIGIT` for a byte Node's forgiving decoder skips.
const NOT_A_DIGIT: u8 = u8::MAX;
const BASE64_DIGITS: [u8; 256] = {
    let mut digits = [NOT_A_DIGIT; 256];
    let mut value = 0;
    while value < B64.len() {
        digits[B64[value] as usize] = value as u8;
        value += 1;
    }
    digits[b'-' as usize] = digits[b'+' as usize];
    digits[b'_' as usize] = digits[b'/' as usize];
    digits
};
/// The bits one Base64 digit carries, and one decoded byte's.
const BASE64_DIGIT_BITS: u32 = 6;
const BYTE_BITS: u32 = u8::BITS;

/// Base64 decode: ignores whitespace and foreign bytes, accepts both
/// alphabets, stops at `=` (Node's forgiving decoder).
pub(crate) fn base64_decode(input: &[u8]) -> Vec<u8> {
    base64_decode_digits(input.iter().copied(), input.len())
}

/// `base64_decode` over the `length` characters `input` yields, one table read per character.
fn base64_decode_digits(input: impl Iterator<Item = u8>, length: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        length / BASE64_DIGIT_QUANTUM * BASE64_BYTE_QUANTUM + BASE64_BYTE_QUANTUM,
    );
    let (mut acc, mut bits) = (0u32, 0u32);
    for byte in input.take_while(|&byte| byte != b'=') {
        let digit = BASE64_DIGITS[usize::from(byte)];
        if digit == NOT_A_DIGIT {
            continue;
        }
        acc = (acc << BASE64_DIGIT_BITS) | u32::from(digit);
        bits += BASE64_DIGIT_BITS;
        if bits >= BYTE_BITS {
            bits -= BYTE_BITS;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// Hex decode: drops a trailing half byte and stops at the first invalid pair.
pub(crate) fn hex_decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for pair in input.chunks(2) {
        if pair.len() < 2 {
            break;
        }
        let (Some(hi), Some(lo)) = (
            char::from(pair[0]).to_digit(16),
            char::from(pair[1]).to_digit(16),
        ) else {
            break;
        };
        out.push(((hi << 4) | lo) as u8);
    }
    out
}

/// One byte per character: the Latin-1 text Node gives JavaScript for raw octets
/// (c-ares names, HTTP head fields, and similar byte-string protocol data).
pub(crate) fn latin1_text(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}
