//! Base64 chunk reading and decoding, with the last-chunk rules of the Forgiving Base64 decoder.
use super::*;

/// Characters in a full group, which decodes to three bytes.
const GROUP_CHARS: usize = 4;
/// The fewest characters a padded group can have: one character alone holds no whole byte.
const MIN_PADDED_CHARS: usize = 2;
/// Bits carried by one alphabet character.
const SEXTET_BITS: u32 = 6;
/// Bits in a full group.
const GROUP_BITS: u32 = SEXTET_BITS * GROUP_CHARS as u32;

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
            GROUP_CHARS => ChunkKind::Full,
            1 => ChunkKind::PartialOne,
            _ => ChunkKind::Partial,
        };
        return Some((group, kind, index));
    }
    if group.len() < MIN_PADDED_CHARS {
        return None;
    }
    let (kind, index) = padded_chunk(group.len(), bytes, index);
    Some((group, kind, index))
}

fn collect_group(alphabet: &[u8; 64], bytes: &[u8], start: usize) -> Option<(Vec<u8>, usize)> {
    let mut group = Vec::new();
    let mut index = start;
    while group.len() < GROUP_CHARS {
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
    let expected_padding = GROUP_CHARS - group_len;
    let kind = if padding == expected_padding && index == bytes.len() {
        ChunkKind::Padded
    } else if padding < expected_padding && index == bytes.len() {
        ChunkKind::PartialPadded
    } else {
        ChunkKind::BadPadding
    };
    (kind, index)
}

/// Packs the group's characters into one word, then reads the bytes they hold from its top.
fn decode_group(alphabet: &[u8; 64], group: &[u8], strict: bool) -> Option<Vec<u8>> {
    let mut word = 0u32;
    for byte in group {
        word = word << SEXTET_BITS | alphabet_value(alphabet, *byte)?;
    }
    let bits = group.len() as u32 * SEXTET_BITS;
    let leftover_bits = bits % u8::BITS;
    let byte_count = (bits / u8::BITS) as usize;
    if byte_count == 0 || (strict && word & ((1 << leftover_bits) - 1) != 0) {
        return None;
    }
    let aligned = (word << (GROUP_BITS - bits)).to_be_bytes();
    Some(aligned[1..=byte_count].to_vec())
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
