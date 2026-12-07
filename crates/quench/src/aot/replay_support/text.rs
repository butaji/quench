//! The text a message or a string is built in (`quench_text_*`): a static first block every text reuses, then arena
//! blocks as it grows.

/// The text a message or a string is built in (`quench_text_*`): its bytes, their length and capacity. It starts in
/// `TEXT_FIRST`, so building a short text allocates nothing, and moves to a larger arena block as it fills. The
/// collector reads its block's word as a root.
pub(crate) static mut TEXT: (*mut u8, usize, usize) = (core::ptr::null_mut(), 0, 0);
/// The capacity of a text's first block: a static one, reused by every text.
const TEXT_FIRST_BYTES: usize = 256;
static mut TEXT_FIRST: [u8; TEXT_FIRST_BYTES] = [0; TEXT_FIRST_BYTES];
/// The text's bytes past ASCII, as the high bits of the units its appends copied (`copy_bytes`): proved as each piece is
/// copied, so ending the text as a string reads its flag without testing its bytes again.
static mut TEXT_HIGH: u64 = 0;
/// The high bit of every byte of a word: a word's bytes are ASCII where it has none of them.
const HIGH_BITS: u64 = u64::from_ne_bytes([0x80; size_of::<u64>()]);

/// Starts a text.
#[unsafe(no_mangle)]
pub extern "C" fn quench_text_begin() {
    // SAFETY: the run's one thread owns the text and its first block.
    unsafe {
        TEXT = (
            core::ptr::addr_of_mut!(TEXT_FIRST).cast::<u8>(),
            0,
            TEXT_FIRST_BYTES,
        );
        TEXT_HIGH = 0;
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
        TEXT_HIGH |= copy_bytes(bytes, at.add(length));
    }
}

/// Copies `bytes` to `to`: a count up to two words as two overlapping pieces of the widest unit it holds twice (a literal
/// piece or a number's digits, where a call to `memcpy` costs more than the copy), a longer one by `memcpy`. Answers the
/// copied units ORed, whose `HIGH_BITS` mark a byte past ASCII (a long piece's, tested apart: `is_ascii`).
///
/// # Safety
/// `to` must have room for `bytes`, and not overlap them.
#[inline(always)]
unsafe fn copy_bytes(bytes: &[u8], to: *mut u8) -> u64 {
    // SAFETY: the caller's contract; each piece lies within the `count` bytes at either end.
    unsafe {
        match bytes.len() {
            0 => 0,
            1 => {
                *to = bytes[0];
                u64::from(bytes[0])
            }
            2..4 => copy_ends::<u16>(bytes, to).into(),
            4..8 => copy_ends::<u32>(bytes, to).into(),
            8..=16 => copy_ends::<u64>(bytes, to),
            count => {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), to, count);
                if is_ascii(bytes) { 0 } else { HIGH_BITS }
            }
        }
    }
}

/// Copies `bytes`, at least one `U` and at most two, to `to` as their first and last `U`, which overlap; answers the
/// two ORed.
///
/// # Safety
/// As `copy_bytes`, with `size_of::<U>() <= bytes.len() <= 2 * size_of::<U>()`.
#[inline(always)]
unsafe fn copy_ends<U: Copy + core::ops::BitOr<Output = U>>(bytes: &[u8], to: *mut u8) -> U {
    let last = bytes.len() - size_of::<U>();
    // SAFETY: the caller's contract.
    unsafe {
        let (first, end) = (
            bytes.as_ptr().cast::<U>().read_unaligned(),
            bytes.as_ptr().add(last).cast::<U>().read_unaligned(),
        );
        to.cast::<U>().write_unaligned(first);
        to.add(last).cast::<U>().write_unaligned(end);
        first | end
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
        let capacity = (2 * capacity).max(needed);
        let (grown, _) = super::super::arena::grow_unzeroed(capacity, false);
        core::ptr::copy_nonoverlapping(at, grown, length);
        TEXT_HIGH |= copy_bytes(bytes, grown.add(length));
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

/// Bytes of a string's length word, before its bytes (`closed_code::STRING_LENGTH_BYTES`).
const STRING_LENGTH_BYTES: usize = 8;
/// The length word's flag of a string with a unit past ASCII (`closed_code::STRING_NON_ASCII`).
const STRING_NON_ASCII: usize = 1 << (usize::BITS - 1);

/// Ends the text as a string value: an arena copy of its length word, flagged where a byte lies past ASCII, then its
/// bytes (`kinds::Val::Str`).
pub(crate) extern "C" fn text_string() -> *const u8 {
    // SAFETY: the run's one thread owns the text, whose `written` bytes are at `at`; the copy has room for them past
    // its length word.
    unsafe {
        let (at, written, _) = TEXT;
        let text = core::slice::from_raw_parts(at, written);
        let string = super::super::arena::bytes_allocate(STRING_LENGTH_BYTES + written);
        let flag = if TEXT_HIGH & HIGH_BITS == 0 { 0 } else { STRING_NON_ASCII };
        string.cast::<usize>().write_unaligned(written | flag);
        copy_bytes(text, string.add(STRING_LENGTH_BYTES));
        string
    }
}

/// Whether `bytes` are ASCII, a word at a time: their whole words, and for a count past a whole word its last word,
/// which overlaps the one before it, so no byte is tested alone.
fn is_ascii(bytes: &[u8]) -> bool {
    const WORD: usize = size_of::<u64>();
    let Some(last) = bytes.len().checked_sub(WORD) else {
        return bytes.is_ascii();
    };
    let word = |chunk: &[u8]| chunk.try_into().map_or(0, u64::from_ne_bytes);
    let tail = word(&bytes[last..]);
    bytes.chunks_exact(WORD).fold(tail, |any, chunk| any | word(chunk)) & HIGH_BITS == 0
}

/// `undefined`'s word (`closed_code::UNDEFINED_WORD`): it and `null`'s 0 lie below every string value's address.
const UNDEFINED_WORD: usize = 1;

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
        let count = word & !STRING_NON_ASCII;
        word == right.cast::<usize>().read_unaligned()
            && core::slice::from_raw_parts(left.add(STRING_LENGTH_BYTES), count)
                == core::slice::from_raw_parts(right.add(STRING_LENGTH_BYTES), count)
    }
}
