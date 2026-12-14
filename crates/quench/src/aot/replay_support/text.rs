//! The text a message or a string is built in (`quench_text_*`): a static first block every text reuses, then arena
//! blocks as it grows.

use super::super::utf8::{CONTINUATION_MASK, CONTINUATION_SHIFT, CONTINUATION_TAG, SUPPLEMENTARY};

/// The text a message or a string is built in (`quench_text_*`): its bytes, their length and capacity. It starts in
/// `TEXT_FIRST`, so building a short text allocates nothing, and moves to a larger arena block as it fills. The
/// collector reads its block's word as a root.
pub(crate) static mut TEXT: (*mut u8, usize, usize) = (core::ptr::null_mut(), 0, 0);
/// The capacity of a text's first block: a static one, reused by every text.
const TEXT_FIRST_BYTES: usize = 256;
static mut TEXT_FIRST: [u8; TEXT_FIRST_BYTES] = [0; TEXT_FIRST_BYTES];

/// Starts a text.
#[unsafe(no_mangle)]
pub extern "C" fn quench_text_begin() {
    // SAFETY: the run's one thread owns the text and its first block.
    unsafe {
        TEXT = (
            core::ptr::addr_of_mut!(TEXT_FIRST).cast::<u8>(),
            0,
            TEXT_FIRST_BYTES,
        )
    };
}

/// Appends `bytes` to the message.
pub(super) fn text_append(bytes: &[u8]) {
    // SAFETY: the run's one thread owns the text; a full block is copied to one with room first.
    unsafe {
        let (at, length, capacity) = TEXT;
        if length + bytes.len() > capacity {
            return grown_append(bytes);
        }
        TEXT.1 = length + bytes.len();
        copy_bytes(bytes, at.add(length));
    }
}

/// The most words a copy by two overlapping words covers: a copy of a count up to this many words is two words.
const OVERLAPPING_COPY_WORDS: usize = 2;
/// The capacity a full text grows by.
const TEXT_GROWTH: usize = 2;

/// Copies `bytes` to `to`: a count of one to two words as its first and last words, which overlap (a literal piece or a
/// number's digits, where a call to `memcpy` costs more than the copy), any other by `memcpy`.
///
/// # Safety
/// `to` must have room for `bytes`, and not overlap them.
#[inline(always)]
unsafe fn copy_bytes(bytes: &[u8], to: *mut u8) {
    const WORD: usize = size_of::<u64>();
    let count = bytes.len();
    // SAFETY: the caller's contract; both words lie within the `count` bytes at either end.
    unsafe {
        if (WORD..=OVERLAPPING_COPY_WORDS * WORD).contains(&count) {
            let (first, last) = (
                bytes.as_ptr().cast::<u64>().read_unaligned(),
                bytes
                    .as_ptr()
                    .add(count - WORD)
                    .cast::<u64>()
                    .read_unaligned(),
            );
            to.cast::<u64>().write_unaligned(first);
            to.add(count - WORD).cast::<u64>().write_unaligned(last);
        } else {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), to, count);
        }
    }
}

/// Appends `bytes` to a text with no room for them, moved first to an arena block with room: twice its capacity, or
/// the room needed where that is more. Out of line, so the append with room saves no registers.
#[cold]
#[inline(never)]
fn grown_append(bytes: &[u8]) {
    // SAFETY: the run's one thread owns the text, whose `length` bytes lie at `at`.
    unsafe {
        let (at, length, capacity) = TEXT;
        let needed = length + bytes.len();
        let capacity = (TEXT_GROWTH * capacity).max(needed);
        let (grown, _) = super::super::arena::grow_unzeroed(capacity, false);
        core::ptr::copy_nonoverlapping(at, grown, length);
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), grown.add(length), bytes.len());
        TEXT = (grown, needed, capacity);
    }
}

/// Appends the `length` bytes at `text` to the message, `undefined` for null.
///
/// # Safety
/// A non-null `text` must address `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_text_bytes(text: *const u8, length: usize) {
    // SAFETY: the caller's contract.
    text_append(if text.is_null() {
        b"undefined"
    } else {
        unsafe { core::slice::from_raw_parts(text, length) }
    });
}

/// Appends the decimal digits of the integer `value` to the message.
#[unsafe(no_mangle)]
pub extern "C" fn quench_text_integer(value: i64) {
    super::integer_digits(value, text_append);
}

/// Ends the message: its bytes (null for an empty one), their length written to `length`.
///
/// # Safety
/// `length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_text_end(length: *mut usize) -> *const u8 {
    // SAFETY: the run's one thread owns the text; the caller's contract. A text still in the static first block, which
    // the next text reuses, moves to an arena block of its own.
    unsafe {
        let (at, written, _) = TEXT;
        *length = written;
        match (
            written,
            at == core::ptr::addr_of_mut!(TEXT_FIRST).cast::<u8>(),
        ) {
            (0, _) => core::ptr::null(),
            (_, false) => at,
            (_, true) => {
                let (kept, _) = super::super::arena::grow_unzeroed(written, false);
                core::ptr::copy_nonoverlapping(at, kept, written);
                kept
            }
        }
    }
}

/// Bytes of a string's length word, before its bytes (`ValueLayout::STRING_LENGTH_BYTES`).
const STRING_LENGTH_BYTES: usize = super::super::value_encoding::ValueLayout::STRING_LENGTH_BYTES as usize;

/// A string's byte count, from its length word (`ValueLayout::string_length`).
fn string_count(word: usize) -> usize {
    super::super::value_encoding::ValueLayout::string_length(word as u64) as usize
}

/// Ends the text as a string value: an arena copy of its length word, flagged where a byte lies past ASCII, then its
/// bytes (`kinds::Val::Str`).
#[unsafe(export_name = "quench_text_string")]
pub(crate) extern "C" fn text_string() -> *const u8 {
    // SAFETY: the run's one thread owns the text, whose `written` bytes are at `at`; the copy has room for them past
    // its length word.
    unsafe {
        let (at, written, _) = TEXT;
        let string = super::super::arena::bytes_allocate(STRING_LENGTH_BYTES + written);
        let ascii = is_ascii(core::slice::from_raw_parts(at, written));
        let word = super::super::value_encoding::ValueLayout::string_length_word(written as u64, !ascii);
        string.cast::<usize>().write_unaligned(word as usize);
        if written > 0 {
            core::ptr::copy_nonoverlapping(at, string.add(STRING_LENGTH_BYTES), written);
        }
        string
    }
}

/// Whether `bytes` are ASCII, a word at a time: their whole words, and for a count past a whole word its last word,
/// which overlaps the one before it, so no byte is tested alone.
fn is_ascii(bytes: &[u8]) -> bool {
    const WORD: usize = size_of::<u64>();
    const HIGH_BITS: u64 = u64::from_ne_bytes([0x80; WORD]);
    let Some(last) = bytes.len().checked_sub(WORD) else {
        return bytes.is_ascii();
    };
    let word = |chunk: &[u8]| chunk.try_into().map_or(0, u64::from_ne_bytes);
    let tail = word(&bytes[last..]);
    bytes
        .as_chunks::<WORD>()
        .0
        .iter()
        .fold(tail, |any, chunk| any | word(chunk))
        & HIGH_BITS
        == 0
}

/// `undefined`'s word (`ValueLayout::UNDEFINED_WORD`): it and `null`'s 0 lie below every string value's address.
pub(crate) const UNDEFINED_WORD: usize = super::super::value_encoding::ValueLayout::UNDEFINED_WORD as usize;

/// The text of the string value word `string`: its bytes, or what `undefined` and `null` read as.
///
/// # Safety
/// A word above `UNDEFINED_WORD` must address a string value: its length word, then that many bytes.
pub(crate) unsafe fn string_text<'a>(string: *const u8) -> &'a [u8] {
    match string as usize {
        0 => b"null",
        UNDEFINED_WORD => b"undefined",
        // SAFETY: the caller's contract.
        _ => unsafe {
            let count = string_count(string.cast::<usize>().read_unaligned());
            core::slice::from_raw_parts(string.add(STRING_LENGTH_BYTES), count)
        },
    }
}

/// Appends the text of the string value word `string` (`String(value)` of a string, `undefined` or `null`).
///
/// # Safety
/// `string_text`'s contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_text_string_value(string: *const u8) {
    // SAFETY: the caller's contract.
    text_append(unsafe { string_text(string) });
}

/// The order of the string values at `left` and `right` by their UTF-16 units (ECMA-262 IsLessThan of two strings):
/// -1, 0 or 1. Their UTF-8 bytes order as their code points do, so the order is the first differing code point's, by
/// its first unit (`utf16_key`), else the shorter's first.
///
/// # Safety
/// Each must address a string value: its length word, then that many bytes of UTF-8 text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_strings_order(left: *const u8, right: *const u8) -> i32 {
    // SAFETY: the caller's contract.
    unsafe {
        let count = |string: *const u8| string_count(string.cast::<usize>().read_unaligned());
        let (a, b) = (
            left.add(STRING_LENGTH_BYTES),
            right.add(STRING_LENGTH_BYTES),
        );
        let (a_count, b_count) = (count(left), count(right));
        let common = a_count.min(b_count);
        let mut at = 0;
        while at < common && *a.add(at) == *b.add(at) {
            at += 1;
        }
        if at == common {
            return a_count.cmp(&b_count) as i32;
        }
        // Equal bytes before `at` end equal code points, so both differ within one code point's bytes.
        while at > 0 && *a.add(at) & CONTINUATION_MASK == CONTINUATION_TAG {
            at -= 1;
        }
        utf16_key(code_point(a.add(at))).cmp(&utf16_key(code_point(b.add(at)))) as i32
    }
}

/// A continuation byte's payload bits.
const CONTINUATION_PAYLOAD: u32 = 0x3F;
const TWO_BYTE_LEAD: u8 = 0xE0;
const THREE_BYTE_LEAD: u8 = 0xF0;
const TWO_BYTE_PAYLOAD: u32 = 0x1F;
const THREE_BYTE_PAYLOAD: u32 = 0x0F;
const FOUR_BYTE_PAYLOAD: u32 = 0x07;
/// Continuation bytes after the lead byte of a three-byte sequence.
const THREE_BYTE_CONTINUATIONS: usize = 2;
/// Continuation bytes after the lead byte of a four-byte sequence.
const FOUR_BYTE_CONTINUATIONS: usize = 3;

/// The code point whose UTF-8 sequence starts at `bytes`.
///
/// # Safety
/// `bytes` addresses a whole UTF-8 sequence.
unsafe fn code_point(bytes: *const u8) -> u32 {
    // SAFETY: the caller's contract.
    unsafe {
        let lead = *bytes;
        let (continuations, payload) = match lead {
            _ if lead < CONTINUATION_TAG => return u32::from(lead),
            _ if lead < TWO_BYTE_LEAD => (1, TWO_BYTE_PAYLOAD),
            _ if lead < THREE_BYTE_LEAD => (THREE_BYTE_CONTINUATIONS, THREE_BYTE_PAYLOAD),
            _ => (FOUR_BYTE_CONTINUATIONS, FOUR_BYTE_PAYLOAD),
        };
        let mut point = u32::from(lead) & payload;
        for at in 1..=continuations {
            point = point << CONTINUATION_SHIFT | u32::from(*bytes.add(at)) & CONTINUATION_PAYLOAD;
        }
        point
    }
}

/// The first unit's surrogates, the Basic Multilingual Plane's end, and how far a key moves the BMP's units past the
/// surrogates above every supplementary code point's key.
const SURROGATES: u32 = 0xD800;
const PAST_SURROGATES: u32 = 0x10_0000;

/// A key that orders code points as their UTF-16 units do: below the surrogates a unit is the code point; a
/// supplementary code point's high surrogate is in `0xD800..0xDC00`, below the units from `0xE000`.
fn utf16_key(point: u32) -> u32 {
    match point {
        _ if point < SURROGATES => point,
        _ if point >= SUPPLEMENTARY => SURROGATES + (point - SUPPLEMENTARY),
        _ => point + PAST_SURROGATES,
    }
}

/// Whether the string values at `left` and `right` are equal: one length word (its flag a function of the bytes) and
/// the same bytes. An absent value (`null`, `undefined`), which one of them may be, equals no string.
///
/// # Safety
/// Each must address a string value, its length word then that many bytes, or be an absent word while the other
/// addresses one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_strings_equal(left: *const u8, right: *const u8) -> bool {
    if left.addr() <= UNDEFINED_WORD || right.addr() <= UNDEFINED_WORD {
        return false;
    }
    // SAFETY: the caller's contract; equal words name the same count of bytes past each.
    unsafe {
        let word = left.cast::<usize>().read_unaligned();
        let count = string_count(word);
        word == right.cast::<usize>().read_unaligned()
            && core::slice::from_raw_parts(left.add(STRING_LENGTH_BYTES), count)
                == core::slice::from_raw_parts(right.add(STRING_LENGTH_BYTES), count)
    }
}
