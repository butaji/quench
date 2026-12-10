//! The string edge rows of a residual image this process runs (`string_slices`, `text_units`): what an ASCII string
//! serves inline, by byte, a string past ASCII serves here, by the UTF-16 units of its UTF-8 bytes: its `length`, the
//! unit `charCodeAt` reads, and `substring`, cut by the engine's one row of the cut (`staged::string_cut`) and written
//! into the text. A cut that splits a surrogate pair, which no UTF-8 text holds, the image restarts as the engine's.
use quench_layers::engine::closed_code::{STRING_LENGTH_BYTES, STRING_NON_ASCII};
use quench_runtime::tier_surface::Native;

/// The answer of `quench_string_unit` at an index past the string's units.
pub(super) const NO_UNIT: i32 = -1;

/// The length word and the text of the string value at `string`.
///
/// # Safety
/// `string` addresses a string value alive for `'a`: its length word, then that many bytes of UTF-8 text
/// (`text::text_string`).
unsafe fn text<'a>(string: *const u8) -> (u64, &'a str) {
    // SAFETY: the caller's contract.
    unsafe {
        let word = string.cast::<u64>().read_unaligned();
        let count = (word & !STRING_NON_ASCII) as usize;
        let bytes = core::slice::from_raw_parts(string.add(STRING_LENGTH_BYTES as usize), count);
        (word, core::str::from_utf8_unchecked(bytes))
    }
}

/// The count of UTF-16 units of the string value at `string`.
///
/// # Safety
/// As `text`.
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_string_units(string: *const u8) -> i32 {
    // SAFETY: the caller's contract.
    let (_, text) = unsafe { text(string) };
    super::wide_text::unit_count(text) as i32
}

/// The UTF-16 unit at `index` of the string value at `string`, else `NO_UNIT`.
///
/// # Safety
/// As `text`.
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_string_unit(string: *const u8, index: i32) -> i32 {
    // SAFETY: the caller's contract.
    let (_, text) = unsafe { text(string) };
    usize::try_from(index)
        .ok()
        .and_then(|index| super::wide_text::Cursor::new(text).unit(index))
        .map_or(NO_UNIT, i32::from)
}

/// Writes into the support's text `substring(start, end)` of the string value `string`; whether it did.
///
/// # Safety
/// As `text`.
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_text_substring(
    string: *const u8,
    start: i32,
    end: i32,
) -> bool {
    // SAFETY: the caller's contract.
    let (word, text) = unsafe { text(string) };
    let cut = |length: usize| {
        quench_runtime::staged::string_cut(
            Native::StringSubstring,
            length as i64,
            start.into(),
            end.into(),
        )
    };
    let piece = match word & STRING_NON_ASCII {
        0 => &text[cut(text.len())],
        _ => match super::wide_text::Cursor::new(text)
            .slice(cut(super::wide_text::unit_count(text)))
        {
            Some(piece) => piece,
            None => return false,
        },
    };
    super::edges::quench_text_begin();
    // SAFETY: `piece` is a whole slice.
    unsafe { super::edges::quench_text_bytes(piece.as_ptr(), piece.len()) };
    true
}
