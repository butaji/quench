//! The text natives of `internalBinding('buffer')`: decoding bytes into strings
//! (`StringBytes::Encode`), encoding strings into the bytes a write stores
//! (`StringBytes::Write`), and the per-encoding slice and write natives.
use super::*;
use crate::modules::buffer_codec as codec;

/// The high bits a UTF-8 continuation byte is tested with, and the value they must hold.
const UTF8_CONTINUATION_TAG_MASK: u8 = 0xc0;
const UTF8_CONTINUATION_TAG: u8 = 0x80;

/// `StringBytes::Encode` past the longest string the engine can hold.
fn string_too_long(c: &mut Context<'_>) -> RootedError {
    throw_plain_coded(
        c,
        Plain::Error,
        crate::modules::codes::STRING_TOO_LONG,
        &format!(
            "Cannot create a string longer than 0x{:x} characters",
            Context::MAX_STRING_CODE_UNITS
        ),
    )
}

/// `StringBytes::Encode`: decoded bytes as a string, within the engine's length limit.
pub(crate) fn decode_bytes(
    c: &mut Context<'_>,
    bytes: &[u8],
    encoding: &str,
) -> Result<RootId, RootedError> {
    let decoded = codec::decode_limited(bytes, encoding, Context::MAX_STRING_CODE_UNITS);
    decoded_string(c, decoded)
}

/// A decoding as a string, or the error past the longest string. Bytes that spell their text
/// directly (valid UTF-8 under `utf8`, ASCII under `latin1` and `ascii`, and the ASCII
/// spellings of `hex` and Base64) make the string from the text, with no UTF-16 copy
/// (`codec::decode_limited`). A 176 KB ASCII JSON file read as UTF-8 took 0.78 ms through the
/// code units, against Bun's 0.12-0.16 (x86_64 VM, 2026-10-23).
fn decoded_string(
    c: &mut Context<'_>,
    decoded: Option<codec::Decoded<'_>>,
) -> Result<RootId, RootedError> {
    match decoded {
        Some(codec::Decoded::Text(text)) => Ok(c.decoded_string_rooted(&text)),
        Some(codec::Decoded::Units(units)) => Ok(c.string_units_rooted(&units)),
        None => Err(string_too_long(c)),
    }
}

/// The string `[start, end)` of a view makes under `encoding`.
pub(super) fn decode_slice(
    c: &mut Context<'_>,
    view: RootId,
    start: usize,
    end: usize,
    encoding: &str,
) -> Result<RootId, RootedError> {
    // The text leaves the buffer's borrow as an owned copy before the string is made.
    let decoded = c.with_buffer_bytes_rooted(view, |bytes| {
        let bytes = bytes.get(start..end).unwrap_or_default();
        codec::decode_limited(bytes, encoding, Context::MAX_STRING_CODE_UNITS)
            .map(codec::Decoded::into_owned)
    });
    decoded_string(c, decoded.flatten())
}

/// The longest prefix of `encoded` that fits `capacity` without splitting a character
/// (`StringBytes::Write`).
pub(crate) fn writable_prefix(encoded: &[u8], encoding: &str, capacity: usize) -> usize {
    let mut count = capacity.min(encoded.len());
    match encoding {
        "utf8" => {
            // A UTF-8 continuation byte never starts a character.
            while count < encoded.len()
                && encoded[count] & UTF8_CONTINUATION_TAG_MASK == UTF8_CONTINUATION_TAG
            {
                count -= 1;
            }
        }
        "utf16le" => count -= count % UCS2_WIDTH,
        _ => {}
    }
    count
}

/// The bytes `string` encodes to under `encoding`; UTF-8 straight from the string's storage
/// (`NativeContext::string_utf8`), which an ASCII string holds as is. A non-string throws.
pub(super) fn encoded_string(
    c: &mut Context<'_>,
    string: RootId,
    encoding: &str,
) -> Result<Vec<u8>, RootedError> {
    if encoding == "utf8" {
        return c.string_utf8(string)?.ok_or_else(|| not_a_string(c));
    }
    let units = string_units(c, string)?;
    Ok(codec::encode_units(&units, encoding))
}

macro_rules! codecs {
    ($($slice:ident, $write:ident => $encoding:literal;)*) => {$(
        pub(crate) fn $slice(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
            slice(c, args, $encoding)
        }
        pub(crate) fn $write(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
            write(c, args, $encoding)
        }
    )*};
}

codecs! {
    ascii_slice, ascii_write => "ascii";
    base64_slice, base64_write => "base64";
    base64url_slice, base64url_write => "base64url";
    latin1_slice, latin1_write => "latin1";
    hex_slice, hex_write => "hex";
    ucs2_slice, ucs2_write => "utf16le";
    utf8_slice, utf8_write => "utf8";
}

/// `byteLengthUtf8(string)`: lone surrogates count as U+FFFD.
pub(crate) fn byte_length_utf8(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let string = arg(c, args, 0);
    let Some(length) = c.string_utf8_length(string)? else {
        return Err(not_a_string(c));
    };
    Ok(c.number(length as f64))
}

/// `stringLengthUtf8(buffer)`: the UTF-16 length of the bytes decoded with maximal-subpart
/// U+FFFD replacement.
pub(crate) fn string_length_utf8(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let length = c.with_buffer_bytes_rooted(value, |bytes| {
        String::from_utf8_lossy(bytes)
            .chars()
            .map(char::len_utf16)
            .sum::<usize>()
    });
    Ok(c.number(length.unwrap_or_default() as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_writes_stop_at_character_boundaries() {
        let encoded = "a€".as_bytes();
        assert_eq!(writable_prefix(encoded, "utf8", 3), 1);
        assert_eq!(writable_prefix(encoded, "utf8", 4), 4);
        assert_eq!(writable_prefix(&[0, 1, 2], "utf16le", 3), 2);
    }
}
