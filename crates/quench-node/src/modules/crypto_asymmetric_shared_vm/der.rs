//! The DER tag-length-value reads and writes behind EC PKCS#8 export.
use quench_runtime::RootedError;

/// The DER tags the EC PKCS#8 walk recognises.
pub(super) const TAG_BIT_STRING: u8 = 0x03;
pub(super) const TAG_OCTET_STRING: u8 = 0x04;
pub(super) const TAG_SEQUENCE: u8 = 0x30;
/// `[1] EXPLICIT`: the public point inside an RFC 5915 ECPrivateKey.
pub(super) const TAG_EC_PUBLIC_KEY: u8 = 0xa1;
/// The bit of a length octet that marks the long form, and the mask of its byte count.
const LONG_FORM: u8 = 0x80;
const LENGTH_COUNT_MASK: u8 = 0x7f;
/// Lengths below this fit one length octet.
const SHORT_FORM_LIMIT: usize = 128;
/// Radix of the big-endian bytes a long-form length is read from.
const BYTE_RADIX: usize = 256;
/// Room reserved beyond a TLV's content for its tag and length octets.
const TLV_HEADER_CAPACITY: usize = 8;

/// The error for a PKCS#8 export whose DER structure does not match what it expects.
pub(super) fn der_error() -> RootedError {
    RootedError::host("EC PKCS#8 export had an invalid DER structure")
}

/// The TLV's tag, its content and its whole encoding, read at `cursor`.
pub(super) fn read_tlv<'a>(
    bytes: &'a [u8],
    cursor: &mut usize,
) -> Option<(u8, &'a [u8], &'a [u8])> {
    let start = *cursor;
    let tag = *bytes.get(start)?;
    *cursor = start.checked_add(1)?;
    let length = read_der_length(bytes, cursor)?;
    let content_start = *cursor;
    let content_end = content_start.checked_add(length)?;
    let content = bytes.get(content_start..content_end)?;
    *cursor = content_end;
    Some((tag, content, bytes.get(start..content_end)?))
}

/// The encoding of a TLV with `tag` and `content`.
pub(super) fn encode_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(content.len() + TLV_HEADER_CAPACITY);
    encoded.push(tag);
    append_der_length(&mut encoded, content.len());
    encoded.extend_from_slice(content);
    encoded
}

fn read_der_length(bytes: &[u8], cursor: &mut usize) -> Option<usize> {
    let first = *bytes.get(*cursor)?;
    *cursor += 1;
    if first & LONG_FORM == 0 {
        return Some(usize::from(first));
    }
    let count = usize::from(first & LENGTH_COUNT_MASK);
    if count == 0 || count > std::mem::size_of::<usize>() {
        return None;
    }
    let start = *cursor;
    let end = start.checked_add(count)?;
    let encoded = bytes.get(start..end)?;
    let mut length = 0usize;
    for byte in encoded {
        length = length
            .checked_mul(BYTE_RADIX)?
            .checked_add(usize::from(*byte))?;
    }
    *cursor = end;
    Some(length)
}

fn append_der_length(output: &mut Vec<u8>, length: usize) {
    if length < SHORT_FORM_LIMIT {
        output.push(length as u8);
        return;
    }
    let bytes = length.to_be_bytes();
    let first = bytes
        .iter()
        .position(|byte| *byte != 0)
        .unwrap_or(bytes.len() - 1);
    output.push(LONG_FORM | (bytes.len() - first) as u8);
    output.extend_from_slice(&bytes[first..]);
}
