//! VM-independent byte codecs used by Node Buffer and string-decoder APIs.

use quench_runtime::units::HEXADECIMAL_RADIX;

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
            base64_decode(&input.iter().map(|unit| *unit as u8).collect::<Vec<_>>())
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

/// Decode bytes to UTF-16 code units under a canonical encoding.
pub(crate) fn decode_units(bytes: &[u8], encoding: &str) -> Vec<u16> {
    decode_units_limited(bytes, encoding, usize::MAX).expect("unbounded codec output length")
}

/// A hex string spells each byte as two digits.
pub(crate) const HEX_CHARACTERS_PER_BYTE: usize = 2;
/// Bits in one hexadecimal digit: the radix is a power of two.
const HEX_DIGIT_BITS: u32 = HEXADECIMAL_RADIX.trailing_zeros();
/// Bits in one base64 digit: the alphabet holds 64 symbols.
const BASE64_DIGIT_BITS: u32 = B64.len().trailing_zeros();
/// The seven low bits of a byte: the part of each byte Node's `ascii` decoding keeps.
const ASCII_MASK: u8 = u8::MAX >> 1;

/// Check the resulting string's UTF-16 length before allocating its unit storage.
/// The caller supplies the original runtime limit; public mutable exports are not read.
pub(crate) fn decode_units_limited(
    bytes: &[u8],
    encoding: &str,
    maximum: usize,
) -> Option<Vec<u16>> {
    if direct_unit_count(bytes, encoding)?.is_some_and(|length| length > maximum) {
        return None;
    }
    match encoding {
        "latin1" => Some(bytes.iter().map(|byte| u16::from(*byte)).collect()),
        "ascii" => Some(
            bytes
                .iter()
                .map(|byte| u16::from(byte & ASCII_MASK))
                .collect(),
        ),
        "utf16le" => Some(
            bytes
                .as_chunks::<{ std::mem::size_of::<u16>() }>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect(),
        ),
        "hex" => Some(hex::encode(bytes).encode_utf16().collect()),
        "base64" => Some(base64_encode(bytes, true, false).encode_utf16().collect()),
        "base64url" => Some(base64_encode(bytes, false, true).encode_utf16().collect()),
        _ => utf8_units_limited(bytes, maximum),
    }
}

/// The UTF-16 length an encoding produces, when it is known without encoding.
/// `None` means the length overflows; `Some(None)` means the encoding has no direct length.
fn direct_unit_count(bytes: &[u8], encoding: &str) -> Option<Option<usize>> {
    Some(match encoding {
        "latin1" | "ascii" => Some(bytes.len()),
        "hex" => Some(bytes.len().checked_mul(HEX_CHARACTERS_PER_BYTE)?),
        "utf16le" => Some(bytes.len() / std::mem::size_of::<u16>()),
        "base64" | "base64url" => Some(base64_unit_count(bytes.len(), encoding)?),
        _ => None,
    })
}

fn base64_unit_count(length: usize, encoding: &str) -> Option<usize> {
    // Each complete three-byte quantum becomes four characters.
    const INPUT_QUANTUM: usize = 3;
    const OUTPUT_QUANTUM: usize = 4;
    let complete = (length / INPUT_QUANTUM).checked_mul(OUTPUT_QUANTUM)?;
    let tail = match (length % INPUT_QUANTUM, encoding) {
        (0, _) => 0,
        (_, "base64") => OUTPUT_QUANTUM,
        (remainder, _) => remainder + 1,
    };
    complete.checked_add(tail)
}

fn utf8_units_limited(bytes: &[u8], maximum: usize) -> Option<Vec<u16>> {
    let text = String::from_utf8_lossy(bytes);
    if bytes.len() > maximum && text.encode_utf16().count() > maximum {
        return None;
    }
    Some(text.encode_utf16().collect())
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// A byte that is no digit of either alphabet (`BASE64_DIGITS`).
const NOT_BASE64: u8 = u8::MAX;
/// Each byte's digit in either alphabet, derived from `B64` with the URL-safe `-` and `_`.
const BASE64_DIGITS: [u8; 256] = {
    let mut digits = [NOT_BASE64; 256];
    let mut digit = 0;
    while digit < B64.len() {
        digits[B64[digit] as usize] = digit as u8;
        digit += 1;
    }
    digits[b'-' as usize] = digits[b'+' as usize];
    digits[b'_' as usize] = digits[b'/' as usize];
    digits
};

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

/// Base64 decode: ignores whitespace and foreign bytes, accepts both
/// alphabets, stops at `=` (Node's forgiving decoder).
pub(crate) fn base64_decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0u32;
    for &byte in input {
        if byte == b'=' {
            break;
        }
        let digit = BASE64_DIGITS[byte as usize];
        if digit == NOT_BASE64 {
            continue;
        }
        acc = (acc << BASE64_DIGIT_BITS) | digit as u32;
        bits += BASE64_DIGIT_BITS;
        if bits >= u8::BITS {
            bits -= u8::BITS;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// Hex decode: drops a trailing half byte and stops at the first invalid pair.
pub(crate) fn hex_decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for pair in input.chunks(HEX_CHARACTERS_PER_BYTE) {
        if pair.len() < HEX_CHARACTERS_PER_BYTE {
            break;
        }
        let (Some(hi), Some(lo)) = (
            char::from(pair[0]).to_digit(HEXADECIMAL_RADIX),
            char::from(pair[1]).to_digit(HEXADECIMAL_RADIX),
        ) else {
            break;
        };
        out.push(((hi << HEX_DIGIT_BITS) | lo) as u8);
    }
    out
}

/// One byte per character: the Latin-1 text Node gives JavaScript for raw octets
/// (c-ares names, HTTP head fields, and similar byte-string protocol data).
pub(crate) fn latin1_text(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}
