//! Early errors of a pattern's character classes: unicode set ranges and escapes inside them.
use super::*;

pub(super) fn validate_unicode_class_ranges(
    pattern: &str,
    unicode_sets: bool,
) -> Result<(), String> {
    let bytes = pattern.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'[' {
            index += usize::from(bytes[index] == b'\\').saturating_add(1);
            continue;
        }
        let start = index + 1;
        let end = character_class_end(bytes, start);
        for dash in start..end {
            if bytes[dash] == b'-'
                && dash > start
                && dash + 1 < end
                && !is_unicode_sets_subtraction(bytes, dash, start, end, unicode_sets)
                && (set_escape_ends_at(bytes, dash) || set_escape_starts_at(bytes, dash + 1))
            {
                return Err(invalid_pattern());
            }
        }
        index = end.saturating_add(1);
    }
    Ok(())
}

fn is_unicode_sets_subtraction(
    bytes: &[u8],
    dash: usize,
    start: usize,
    end: usize,
    unicode_sets: bool,
) -> bool {
    unicode_sets
        && (bytes.get(dash + 1) == Some(&b'-') && dash + 1 < end
            || dash > start && bytes[dash - 1] == b'-')
}

fn set_escape_starts_at(bytes: &[u8], start: usize) -> bool {
    start + 1 < bytes.len() && bytes[start] == b'\\' && is_character_class_escape(bytes[start + 1])
}

#[inline]
pub(super) fn is_character_class_escape(escaped: u8) -> bool {
    matches!(
        escaped,
        b'd' | b'D' | b's' | b'S' | b'w' | b'W' | b'p' | b'P'
    )
}
