//! The text JSON.stringify writes: QuoteJSONString of each string form, numbers, and indents.

use super::*;

/// An integer's decimal digits, as Number::toString writes them.
#[inline]
pub(super) fn write_json_integer(value: i32, output: &mut JsonText) {
    output.append_bytes(itoa::Buffer::new().format(value).as_bytes());
}

/// The JSON text a stringification writes: UTF-8 bytes, decoded once when it completes.
pub(super) type JsonText = Vec<u8>;

/// A completed JSON text as a string. Every writer appends UTF-8: ASCII punctuation,
/// literals and numbers, host strings, and JavaScript strings whose lone surrogates it
/// escapes (`write_json_string`).
#[inline]
pub(super) fn json_text_str(text: &[u8]) -> &str {
    debug_assert!(
        std::str::from_utf8(text).is_ok(),
        "JSON text is written as UTF-8"
    );
    // SAFETY: as above, every byte sequence written is UTF-8.
    unsafe { std::str::from_utf8_unchecked(text) }
}

#[inline]
pub(super) fn write_json_string(value: &JsString, output: &mut JsonText) {
    match value.units() {
        Units::Ascii(bytes) => write_json_utf8(bytes, output),
        Units::Latin1(bytes) => write_json_latin1(bytes, output),
        Units::Wide(units) => write_json_units(units, output),
    }
}

/// QuoteJSONString of Latin-1 `bytes`, one unit per byte, without widening them. An ASCII
/// run is `write_json_utf8`'s text; a byte past ASCII is the character it is, written as
/// its UTF-8 bytes. Every byte is escaped by the one rule of `json_escape_needed` and
/// `write_json_scalar`, as in `write_json_utf8`.
pub(super) fn write_json_latin1(bytes: &[u8], output: &mut JsonText) {
    if bytes.is_ascii() {
        write_json_utf8(bytes, output);
        return;
    }
    output.push(b'"');
    let mut run = 0;
    for (index, &byte) in bytes.iter().enumerate() {
        if byte >= FIRST_NON_ASCII_BYTE || json_escape_needed(byte) {
            output.append_bytes(&bytes[run..index]);
            write_json_scalar(char::from(byte), output);
            run = index + 1;
        }
    }
    output.append_bytes(&bytes[run..]);
    output.push(b'"');
}

/// QuoteJSONString of UTF-16 `units`, each lone surrogate escaped as `\uXXXX`.
pub(super) fn write_json_units(units: &[u16], output: &mut JsonText) {
    output.push(b'"');
    let mut index = 0;
    while index < units.len() {
        let unit = units[index];
        let scalar = if let Some(code_point) = units
            .get(index + 1)
            .and_then(|low| unicode::decode_surrogate_pair(unit, *low))
        {
            index += SURROGATE_PAIR_UNITS;
            Some(char::from_u32(code_point).expect("valid surrogate pair"))
        } else {
            index += 1;
            char::from_u32(u32::from(unit))
        };
        match scalar {
            Some(scalar) => write_json_scalar(scalar, output),
            None => write_unicode_escape(u32::from(unit), output),
        }
    }
    output.push(b'"');
}

/// QuoteJSONString of UTF-8 `text`. Every byte QuoteJSONString escapes is ASCII and no
/// multi-byte sequence contains one, so the runs between escapes are copied whole.
pub(super) fn write_json_utf8(text: &[u8], output: &mut JsonText) {
    output.reserve(text.len() + QUOTE_UNITS);
    // Most strings need no escape: one test of their words, then one copy.
    if !text_needs_json_escape(text) {
        output.push(b'"');
        output.extend_from_slice(text);
        output.push(b'"');
        return;
    }
    output.push(b'"');
    let mut run = 0;
    let mut index = 0;
    while index < text.len() {
        // A word of bytes none of which needs an escape is skipped whole.
        if let Some(word) = text.get(index..index + WORD_BYTES)
            && !word_needs_json_escape(u64::from_le_bytes(word.try_into().expect("word bytes")))
        {
            index += WORD_BYTES;
            continue;
        }
        let end = (index + WORD_BYTES).min(text.len());
        for (offset, byte) in text[index..end].iter().enumerate() {
            if json_escape_needed(*byte) {
                output.append_bytes(&text[run..index + offset]);
                write_json_scalar(char::from(*byte), output);
                run = index + offset + 1;
            }
        }
        index = end;
    }
    output.append_bytes(&text[run..]);
    output.push(b'"');
}

pub(super) fn write_json_scalar(scalar: char, output: &mut JsonText) {
    let escape: &[u8] = match scalar {
        '"' => b"\\\"",
        '\\' => b"\\\\",
        '\u{08}' => b"\\b",
        '\u{0c}' => b"\\f",
        '\n' => b"\\n",
        '\r' => b"\\r",
        '\t' => b"\\t",
        scalar if u32::from(scalar) <= u32::from(LAST_CONTROL_CHARACTER) => {
            return write_unicode_escape(u32::from(scalar), output);
        }
        scalar => {
            let mut buffer = [0; char::MAX_LEN_UTF8];
            return output.append_bytes(scalar.encode_utf8(&mut buffer).as_bytes());
        }
    };
    output.append_bytes(escape);
}

/// The `\uXXXX` escape of `code`.
#[inline]
pub(super) fn write_unicode_escape(code: u32, output: &mut JsonText) {
    let _ = write!(output, "\\u{code:04x}");
}

#[inline]
pub(super) fn write_indent(output: &mut JsonText, gap: &str, depth: usize) {
    for _ in 0..depth {
        output.append_bytes(gap.as_bytes());
    }
}
