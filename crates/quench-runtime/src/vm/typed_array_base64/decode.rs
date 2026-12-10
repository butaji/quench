//! Base64 chunk reading and decoding, with the last-chunk rules of the Forgiving Base64 decoder.
use super::*;

#[derive(Clone, Copy, PartialEq)]
enum ChunkKind {
    Full,
    Padded,
    Partial,
    PartialOne,
    PartialPadded,
    BadPadding,
}

/// Reads one chunk of up to four alphabet characters, with whitespace skipped, and its padding.
fn take_group(
    alphabet: &[u8; 64],
    bytes: &[u8],
    start: usize,
) -> Option<(Vec<u8>, ChunkKind, usize)> {
    let (group, index) = collect_group(alphabet, bytes, start)?;
    let index = skip_whitespace(bytes, index);
    if bytes.get(index) != Some(&b'=') {
        let kind = match group.len() {
            4 => ChunkKind::Full,
            1 => ChunkKind::PartialOne,
            _ => ChunkKind::Partial,
        };
        return Some((group, kind, index));
    }
    if group.len() < 2 {
        return None;
    }
    let (kind, index) = padded_chunk(group.len(), bytes, index);
    Some((group, kind, index))
}

fn collect_group(alphabet: &[u8; 64], bytes: &[u8], start: usize) -> Option<(Vec<u8>, usize)> {
    let mut group = Vec::new();
    let mut index = start;
    while group.len() < 4 {
        index = skip_whitespace(bytes, index);
        if index >= bytes.len() || bytes[index] == b'=' {
            break;
        }
        alphabet_value(alphabet, bytes[index])?;
        group.push(bytes[index]);
        index += 1;
    }
    Some((group, index))
}

/// The padding run after a group of `group_len` characters, and what it makes of the chunk.
fn padded_chunk(group_len: usize, bytes: &[u8], index: usize) -> (ChunkKind, usize) {
    let mut index = index;
    let start_padding = index;
    while bytes.get(index) == Some(&b'=') {
        index += 1;
    }
    let padding = index - start_padding;
    index = skip_whitespace(bytes, index);
    let expected_padding = 4 - group_len;
    let kind = if padding == expected_padding && index == bytes.len() {
        ChunkKind::Padded
    } else if padding < expected_padding && index == bytes.len() {
        ChunkKind::PartialPadded
    } else {
        ChunkKind::BadPadding
    };
    (kind, index)
}

fn decode_group(alphabet: &[u8; 64], group: &[u8], strict: bool) -> Option<Vec<u8>> {
    let mut value = [0u32; 4];
    for (index, byte) in group.iter().enumerate() {
        value[index] = alphabet_value(alphabet, *byte)?;
    }
    match group.len() {
        4 => Some(vec![
            (value[0] << 2 | value[1] >> 4) as u8,
            (value[1] << 4 | value[2] >> 2) as u8,
            (value[2] << 6 | value[3]) as u8,
        ]),
        3 if !strict || value[2] & 3 == 0 => Some(vec![
            (value[0] << 2 | value[1] >> 4) as u8,
            (value[1] << 4 | value[2] >> 2) as u8,
        ]),
        2 if !strict || value[1] & 15 == 0 => Some(vec![(value[0] << 2 | value[1] >> 4) as u8]),
        _ => None,
    }
}

/// One decoding step: the group's bytes and the index after it, or how decoding ends.
enum Step {
    Consumed { bytes: Vec<u8>, next: usize },
    Stop,
    Fail,
}

fn decode_step(options: DecodeOptions, input: &[u8], read: usize) -> Step {
    let Some((group, kind, next)) = take_group(options.alphabet, input, read) else {
        return Step::Fail;
    };
    if kind == ChunkKind::BadPadding {
        return Step::Fail;
    }
    let partial = matches!(
        kind,
        ChunkKind::Partial | ChunkKind::PartialOne | ChunkKind::PartialPadded
    );
    if partial && options.last_chunk == LastChunk::StopBeforePartial {
        return Step::Stop;
    }
    if matches!(kind, ChunkKind::PartialOne | ChunkKind::PartialPadded)
        || (kind == ChunkKind::Partial && options.last_chunk == LastChunk::Strict)
    {
        return Step::Fail;
    }
    let strict = options.last_chunk == LastChunk::Strict && kind == ChunkKind::Padded;
    match decode_group(options.alphabet, &group, strict) {
        Some(bytes) => Step::Consumed { bytes, next },
        None => Step::Fail,
    }
}

pub(super) fn decode_base64(input: &str, options: DecodeOptions, limit: usize) -> Decoded {
    let mut decoded = Decoded {
        bytes: Vec::new(),
        read: 0,
        failed: false,
    };
    while decoded.read < input.len() && decoded.bytes.len() < limit {
        match decode_step(options, input.as_bytes(), decoded.read) {
            Step::Consumed { bytes, next } => {
                if decoded.bytes.len() + bytes.len() > limit {
                    break;
                }
                decoded.bytes.extend_from_slice(&bytes);
                decoded.read = next;
            }
            Step::Stop => break,
            Step::Fail => {
                decoded.failed = true;
                break;
            }
        }
    }
    decoded
}
