//! Lua numeral grammar shared by source tokens and string conversion.
//! A token stops before the next operator. A conversion consumes the entire
//! trimmed string and includes its optional sign in the decimal range check.

use crate::ast::Span;
use crate::error::{LuaError, LuaErrorKind};
pub(super) use quench_runtime::staged::host_rows::ParsedNumber as NumLit;

pub(super) const HEX_BASE: u32 = 16;
pub(super) const DECIMAL_BASE: u8 = 10;

pub(super) fn scan_number_token(
    bytes: &[u8],
    pos: &mut usize,
    col: &mut u32,
    span: Span,
) -> Result<NumLit, LuaError> {
    let (value, len) = super::grammar::NUMERAL
        .scan_number(&bytes[*pos..], Some(b".."))
        .ok_or_else(|| bad_num(span))?;
    *pos += len;
    reject_trailing_ident(bytes, *pos, span)?;
    *col += len as u32;
    Ok(value)
}

pub(super) fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + DECIMAL_BASE,
        _ => b - b'A' + DECIMAL_BASE,
    }
}

fn reject_trailing_ident(bytes: &[u8], pos: usize, span: Span) -> Result<(), LuaError> {
    if bytes
        .get(pos)
        .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_')
    {
        return Err(bad_num(span));
    }
    Ok(())
}

fn bad_num(span: Span) -> LuaError {
    LuaError::at(span, LuaErrorKind::MalformedNumber)
}
