//! Early errors of a pattern's quantifiers: where they may appear, and their brace syntax.
use super::*;

pub(super) fn validate_initial_quantifier(pattern: &str) -> Result<(), String> {
    if pattern
        .chars()
        .next()
        .is_some_and(|character| matches!(character, '?' | '*' | '+'))
    {
        return Err(invalid_pattern());
    }
    Ok(())
}

pub(super) fn is_decimal_quantifier(suffix: &str) -> bool {
    let bytes = suffix.as_bytes();
    if bytes.first().copied() != Some(b'{') {
        return false;
    }
    let mut cursor = 1;
    while bytes.get(cursor).is_some_and(u8::is_ascii_digit) {
        cursor += 1;
    }
    if cursor == 1 {
        return false;
    }
    if bytes.get(cursor) == Some(&b',') {
        cursor += 1;
        while bytes.get(cursor).is_some_and(u8::is_ascii_digit) {
            cursor += 1;
        }
    }
    matches!(bytes.get(cursor), Some(b'}') | None)
}

#[inline]
pub(super) fn is_atom_terminator(byte: u8) -> bool {
    matches!(byte, b'^' | b'$' | b'|' | b'(' | b'\\')
}

#[inline]
pub(super) fn is_closed_decimal_quantifier(suffix: &str) -> bool {
    is_decimal_quantifier(suffix) && suffix.as_bytes().contains(&b'}')
}
