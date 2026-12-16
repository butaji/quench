//! Lua 5.4's conversion of a text to a number (`tonumber` of a string, `lua_stringtonumber`): the shared numeral reader
//! (`number_text::numeral`) under Lua's grammar. The support edges that answer `tonumber` (`quench_lua_number`,
//! `quench_lua_number_or`) are defined here too.
use super::edges::string_text;
use super::number_text::{self, LUA};
use super::value_encoding::ValueLayout;

/// The Number of the text `string` as a Lua numeral (`tonumber`), or nil (`MaybeNumber`'s `undefined` bits) where it
/// is none.
///
/// # Safety
/// `string_text`'s contract, or `undefined`'s or `null`'s word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_lua_number(string: *const u8) -> f64 {
    // SAFETY: the caller's contract.
    let number = unsafe { numeral(string) };
    number.unwrap_or(f64::from_bits(ValueLayout::UNDEFINED_NUMBER))
}

/// The Number of the text `string` as a Lua numeral, or `default` where it is none (`tonumber(string) or default`).
///
/// # Safety
/// `string_text`'s contract, or `undefined`'s or `null`'s word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_lua_number_or(string: *const u8, default: f64) -> f64 {
    // SAFETY: the caller's contract.
    let number = unsafe { numeral(string) };
    number.unwrap_or(default)
}

/// The Number `string` holds as a Lua numeral, `None` where it holds none (`undefined` and `null` hold none).
///
/// # Safety
/// `string_text`'s contract.
unsafe fn numeral(string: *const u8) -> Option<f64> {
    match string.addr() as i64 {
        ValueLayout::NULL_WORD | ValueLayout::UNDEFINED_WORD => None,
        // SAFETY: the caller's contract.
        _ => number_text::numeral(unsafe { string_text(string) }, LUA),
    }
}
