//! The byte and word scans JSON parses and writes share: the runs a string ends at, the
//! escapes JSON writes, and the SSE2 blocks that scan them.

use super::*;
use crate::bitset::{ConstBitSet, words_for};

/// Whether byte runs `a` and `b` are equal, compared inline a word at a time: the runs a
/// parse compares, keys and repeated strings, are mostly a few words long.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn same_ascii(a: &[u8], b: &[u8]) -> bool {
    let length = a.len();
    if length != b.len() {
        return false;
    }
    if length < WORD_BYTES {
        return short_run_ends(a) == short_run_ends(b);
    }
    let (a_words, a_tail) = a.as_chunks::<WORD_BYTES>();
    let (b_words, _) = b.as_chunks::<WORD_BYTES>();
    // A partial last word is compared as the word that ends the text, overlapping the one
    // before it.
    a_words
        .iter()
        .zip(b_words)
        .all(|(a_word, b_word)| a_word == b_word)
        && (a_tail.is_empty() || a.last_chunk::<WORD_BYTES>() == b.last_chunk::<WORD_BYTES>())
}

/// Bytes in one SIMD block: an SSE2 register, which the byte scans read whole.
pub(super) const SIMD_BLOCK_BYTES: usize = 16;

/// The bytes of `block` in one SSE2 register, read by an unaligned load.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_load(block: &[u8; SIMD_BLOCK_BYTES]) -> __m128i {
    // SAFETY: SSE2 is part of the x86_64 baseline, and the load reads exactly the block's bytes.
    unsafe { _mm_loadu_si128(block.as_ptr().cast()) }
}

/// The mask of the bytes of `block` that end a string run (`ends_string_run`): bit `i` is set
/// when byte `i` is a quote, an escape or a control byte.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_run_end_mask(block: __m128i) -> u32 {
    // SAFETY: SSE2 is part of the x86_64 baseline, and these intrinsics touch no memory.
    unsafe {
        // A byte is a control byte exactly when its unsigned minimum with the last one is itself.
        let control = _mm_cmpeq_epi8(
            _mm_min_epu8(block, _mm_set1_epi8(LAST_CONTROL_CHARACTER as i8)),
            block,
        );
        let quote = _mm_cmpeq_epi8(block, _mm_set1_epi8(JSON_QUOTE as i8));
        let escape = _mm_cmpeq_epi8(block, _mm_set1_epi8(JSON_ESCAPE as i8));
        _mm_movemask_epi8(_mm_or_si128(_mm_or_si128(quote, escape), control)) as u32
    }
}

/// The mask of the bytes of `block` that are JSON whitespace: bit `i` is set when byte `i` is one.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_whitespace_mask(block: __m128i) -> u32 {
    // SAFETY: SSE2 is part of the x86_64 baseline, and these intrinsics touch no memory.
    unsafe {
        let mut whitespace = _mm_setzero_si128();
        for byte in WHITESPACE_BYTES {
            whitespace = _mm_or_si128(whitespace, _mm_cmpeq_epi8(block, _mm_set1_epi8(byte as i8)));
        }
        _mm_movemask_epi8(whitespace) as u32
    }
}

/// The length of the run of `units` no byte ends (`ends_string_run`), from whole blocks: `Ok`
/// of the offset of the first ending byte, else `Err` of the bytes the blocks covered.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_run_blocks(units: &[u8]) -> Result<usize, usize> {
    let (blocks, _) = units.as_chunks::<SIMD_BLOCK_BYTES>();
    for (index, block) in blocks.iter().enumerate() {
        let mask = sse2_run_end_mask(sse2_load(block));
        if mask != 0 {
            return Ok(index * SIMD_BLOCK_BYTES + mask.trailing_zeros() as usize);
        }
    }
    Err(blocks.len() * SIMD_BLOCK_BYTES)
}

/// `sse2_run_blocks` of the tail after its whole blocks, which is shorter than a block. The
/// tail is padded with quotes, which end a run: an end at or past the tail's length is no end
/// of the tail's own bytes.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_run_tail(tail: &[u8]) -> Option<usize> {
    let mut block = [JSON_QUOTE as u8; SIMD_BLOCK_BYTES];
    block[..tail.len()].copy_from_slice(tail);
    let position = sse2_run_end_mask(sse2_load(&block)).trailing_zeros() as usize;
    (position < tail.len()).then_some(position)
}

/// Units in one SSE2 block of 16-bit units: a register of eight lanes.
#[cfg(target_arch = "x86_64")]
pub(super) const WIDE_BLOCK_UNITS: usize = 8;

/// The bits of a wide block's mask: one per unit of the block.
#[cfg(target_arch = "x86_64")]
pub(super) const WIDE_BLOCK_MASK: u32 = (1 << WIDE_BLOCK_UNITS) - 1;

/// The mask of the units of a wide block that end a string run (`ends_string_run`): bit `i`
/// is set when unit `i` is a quote, an escape or a control unit. A unit is a control unit
/// exactly when none of its bits past the control range is set.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_wide_run_end_mask(block: &[u16; WIDE_BLOCK_UNITS]) -> u32 {
    // SAFETY: SSE2 is part of the x86_64 baseline, and the load reads exactly the block's units.
    unsafe {
        let units = _mm_loadu_si128(block.as_ptr().cast());
        let quote = _mm_cmpeq_epi16(units, _mm_set1_epi16(JSON_QUOTE as i16));
        let escape = _mm_cmpeq_epi16(units, _mm_set1_epi16(JSON_ESCAPE as i16));
        let control_bits = _mm_set1_epi16(!(LAST_CONTROL_CHARACTER as i16));
        let control = _mm_cmpeq_epi16(_mm_and_si128(units, control_bits), _mm_setzero_si128());
        let ends = _mm_or_si128(_mm_or_si128(quote, escape), control);
        // Each lane is all ones or all zeros, which saturating packs keeps; the second copy
        // of the lanes is masked off.
        let packed = _mm_packs_epi16(ends, ends);
        (_mm_movemask_epi8(packed) as u32) & WIDE_BLOCK_MASK
    }
}

/// `sse2_run_blocks` of 16-bit units, a block of eight at a time.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_wide_run_blocks(units: &[u16]) -> Result<usize, usize> {
    let (blocks, _) = units.as_chunks::<WIDE_BLOCK_UNITS>();
    for (index, block) in blocks.iter().enumerate() {
        let mask = sse2_wide_run_end_mask(block);
        if mask != 0 {
            return Ok(index * WIDE_BLOCK_UNITS + mask.trailing_zeros() as usize);
        }
    }
    Err(blocks.len() * WIDE_BLOCK_UNITS)
}

/// `sse2_run_tail` of 16-bit units: the tail is padded with quotes, which end a run.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_wide_run_tail(tail: &[u16]) -> Option<usize> {
    let mut block = [JSON_QUOTE; WIDE_BLOCK_UNITS];
    block[..tail.len()].copy_from_slice(tail);
    let position = sse2_wide_run_end_mask(&block).trailing_zeros() as usize;
    (position < tail.len()).then_some(position)
}

/// The whitespace bytes at the start of `units` in whole blocks: the count stops in the block
/// that holds the first byte which is not whitespace, or at the last whole block.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn sse2_whitespace_blocks(units: &[u8]) -> usize {
    let (blocks, _) = units.as_chunks::<SIMD_BLOCK_BYTES>();
    for (index, block) in blocks.iter().enumerate() {
        // Whitespace bytes are the set bits of the mask, so the first clear bit ends the run.
        let run = (!sse2_whitespace_mask(sse2_load(block))).trailing_zeros() as usize;
        if run < SIMD_BLOCK_BYTES {
            return index * SIMD_BLOCK_BYTES + run;
        }
    }
    blocks.len() * SIMD_BLOCK_BYTES
}

/// The whitespace bytes at the start of `units`, one table load per byte.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn scalar_whitespace_run(units: &[u8]) -> usize {
    units
        .iter()
        .take_while(|&&byte| byte_class_of(byte) == JsonByteClass::Whitespace)
        .count()
}

/// `string_run_length` of bytes a word at a time, for targets without SSE2 blocks. The tail is
/// padded with quotes to a word, as `sse2_run_tail` pads to a block.
#[cfg(not(target_arch = "x86_64"))]
pub(super) fn word_run_length(units: &[u8]) -> Option<usize> {
    let (words, tail) = units.as_chunks::<WORD_BYTES>();
    for (index, word) in words.iter().enumerate() {
        let ends = json_escape_bytes(u64::from_le_bytes(*word));
        if ends != 0 {
            return Some(index * WORD_BYTES + (ends.trailing_zeros() / u8::BITS) as usize);
        }
    }
    let mut padded = [JSON_QUOTE as u8; WORD_BYTES];
    padded[..tail.len()].copy_from_slice(tail);
    let position =
        (json_escape_bytes(u64::from_le_bytes(padded)).trailing_zeros() / u8::BITS) as usize;
    (position < tail.len()).then_some(words.len() * WORD_BYTES + position)
}

/// Whether any byte of `text` needs an escape, by words: the last partial word is padded
/// with spaces, which need none.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn text_needs_json_escape(text: &[u8]) -> bool {
    let (words, rest) = text.as_chunks::<WORD_BYTES>();
    for word in words {
        if word_needs_json_escape(u64::from_le_bytes(*word)) {
            return true;
        }
    }
    let mut padded = [b' '; WORD_BYTES];
    padded[..rest.len()].copy_from_slice(rest);
    word_needs_json_escape(u64::from_le_bytes(padded))
}

/// Bytes scanned at once by `word_needs_json_escape`.
pub(super) const WORD_BYTES: usize = size_of::<u64>();
/// One in each byte of a word, and each byte's high bit.
pub(super) const BYTE_ONES: u64 = u64::MAX / u8::MAX as u64;
pub(super) const BYTE_HIGHS: u64 = BYTE_ONES << (u8::BITS - 1);

/// Whether any byte of `word` needs an escape (`json_escape_needed`): a byte below
/// `LAST_CONTROL_CHARACTER + 1`, or equal to a quote or backslash. Each test borrows into
/// a byte's high bit only from such a byte or from a lower one that already passed, so the
/// word test is exact even though its per-byte bits are not.
pub(super) fn word_needs_json_escape(word: u64) -> bool {
    json_escape_bytes(word) != 0
}

/// The high bit of the bytes of `word` that need an escape (`json_escape_needed`), exact for
/// the lowest of them: a borrow reaches a byte's high bit only from a lower byte that needs
/// one, so only bytes above the lowest can be marked without needing one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn json_escape_bytes(word: u64) -> u64 {
    let below = |bound: u8| word.wrapping_sub(BYTE_ONES * u64::from(bound)) & !word & BYTE_HIGHS;
    let equal = |byte: u8| {
        let difference = word ^ (BYTE_ONES * u64::from(byte));
        difference.wrapping_sub(BYTE_ONES) & !difference & BYTE_HIGHS
    };
    below(LAST_CONTROL_CHARACTER + 1) | equal(b'"') | equal(b'\\')
}

/// QuoteJSONString escapes every code point up to U+001F.
pub(super) const LAST_CONTROL_CHARACTER: u8 = 0x1f;

/// Whether QuoteJSONString writes the ASCII `byte` as an escape rather than as itself.
#[inline]
pub(super) fn json_escape_needed(byte: u8) -> bool {
    matches!(byte, b'"' | b'\\') || byte <= LAST_CONTROL_CHARACTER
}

/// Whether a string's unescaped run ends at `unit`: its closing quote, an escape, or a
/// control unit, which a JSON string may not hold unescaped.
#[inline]
pub(super) const fn ends_string_run(unit: u16) -> bool {
    unit == JSON_QUOTE || unit == JSON_ESCAPE || unit < JSON_UNESCAPED_START
}

/// `ends_string_run` of every byte, as a bitset, so a byte source's run is scanned one bit test
/// per unit.
pub(super) const STRING_RUN_ENDS: ConstBitSet<{ words_for(1 << u8::BITS) }> = {
    let mut ends = ConstBitSet::empty();
    let mut unit = 0;
    while unit < 1 << u8::BITS {
        if ends_string_run(unit as u16) {
            ends.insert(unit);
        }
        unit += 1;
    }
    ends
};
