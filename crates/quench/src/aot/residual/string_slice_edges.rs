//! The `substring` edge row of a residual image this process runs (`string_slices`): the units between two bounds of
//! an ASCII string value, cut by the engine's one row of the cut (`staged::string_cut`), written into the text. A
//! string past ASCII, whose bytes are no units, it does not serve: the image restarts as the engine's run.
use quench_layers::engine::closed_code::{STRING_LENGTH_BYTES, STRING_NON_ASCII};
use quench_runtime::tier_surface::Native;

/// Writes into the support's text `substring(start, end)` of the string value `string`, where it is ASCII; whether it
/// did.
///
/// # Safety
/// `string` addresses a string value: its length word, then that many bytes.
pub(super) unsafe extern "C" fn quench_text_substring(string: *const u8, start: i32, end: i32) -> bool {
    // SAFETY: the caller's contract.
    let word = unsafe { string.cast::<u64>().read_unaligned() };
    if word & STRING_NON_ASCII != 0 {
        return false;
    }
    let units = quench_runtime::staged::string_cut(Native::StringSubstring, word as i64, start.into(), end.into());
    super::edges::quench_text_begin();
    // SAFETY: `units` lies within the string's `word` bytes, past its length word.
    unsafe {
        let bytes = string.add(STRING_LENGTH_BYTES as usize + units.start);
        super::edges::quench_text_bytes(bytes, units.len());
    }
    true
}
