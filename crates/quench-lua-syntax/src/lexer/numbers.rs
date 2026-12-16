//! Numeral tokens: the lexer's view of the numeral grammar, with the source position errors name.

use super::grammar::scan_numeral;
use crate::ast::Span;
use crate::error::{LuaError, LuaErrorKind};

/// The value of a numeral token: an integer, or a float once its spelling leaves the integers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum NumLit {
    Int(i64),
    Float(f64),
}

pub(super) const HEX_BASE: u32 = 16;
pub(super) const DECIMAL_BASE: u8 = 10;

pub(super) fn scan_number_token(
    bytes: &[u8],
    pos: &mut usize,
    col: &mut u32,
    span: Span,
) -> Result<NumLit, LuaError> {
    let (value, len) = scan_numeral(&bytes[*pos..]).ok_or_else(|| bad_num(span))?;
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
