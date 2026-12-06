//! The text a message or a string is built in (`quench_text_*`): a static first block every text reuses, then arena
//! blocks as it grows.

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
    // SAFETY: the run's one thread owns the text; a full block is copied to one with room first. The copy comes last,
    // so the append ends in a jump to `memcpy`.
    unsafe {
        let (at, length, capacity) = TEXT;
        let at = if length + bytes.len() > capacity {
            grown(length + bytes.len())
        } else {
            at
        };
        TEXT.1 = length + bytes.len();
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), at.add(length), bytes.len());
    }
}

/// Moves the text to an arena block with room for `needed` bytes: twice its capacity, or `needed` where that is more.
/// Its block's address.
#[cold]
#[inline(never)]
fn grown(needed: usize) -> *mut u8 {
    // SAFETY: the run's one thread owns the text, whose `length` bytes lie at `at`.
    unsafe {
        let (at, length, capacity) = TEXT;
        let capacity = (super::super::arena::GROWTH_FACTOR * capacity).max(needed);
        let (grown, _) = super::super::arena::grow_unzeroed(capacity, false);
        core::ptr::copy_nonoverlapping(at, grown, length);
        TEXT = (grown, length, capacity);
        grown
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

/// Ends the text as a string value: an arena copy of its length word then its bytes (`kinds::Val::Str`).
pub(crate) extern "C" fn text_string() -> *const u8 {
    // SAFETY: the run's one thread owns the text, whose `written` bytes are at `at`; the copy has room for them past
    // its length word.
    unsafe {
        let (at, written, _) = TEXT;
        let string = super::super::arena::bytes_allocate(STRING_LENGTH_BYTES + written);
        string.cast::<usize>().write_unaligned(written);
        if written > 0 {
            core::ptr::copy_nonoverlapping(at, string.add(STRING_LENGTH_BYTES), written);
        }
        string
    }
}
