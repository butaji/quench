//! Escape validation: where each `\` escape of a pattern ends, and the escapes that are errors.
use super::*;

pub(super) fn validate_unicode_escapes(pattern: &str, unicode_sets: bool) -> Result<(), String> {
    let chars: Vec<char> = pattern.chars().collect();
    let capture_count = pattern_capture_count(pattern);
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '\\' {
            index += 1;
            continue;
        }
        let Some(&escaped) = chars.get(index + 1) else {
            break;
        };
        index = escape_end(&chars, index, escaped, capture_count, unicode_sets)?;
    }
    Ok(())
}

/// The index past the escape `\escaped` at `index`, after validating it.
pub(super) fn escape_end(
    chars: &[char],
    index: usize,
    escaped: char,
    capture_count: usize,
    unicode_sets: bool,
) -> Result<usize, String> {
    match escaped {
        '1'..='9' => backreference_end(chars, index, capture_count),
        'c' => control_escape_end(chars, index),
        'u' => validate_unicode_escape(chars, index + ESCAPE_PREFIX_LENGTH),
        'x' => validate_fixed_hex_escape(chars, index + ESCAPE_PREFIX_LENGTH, HEX_ESCAPE_DIGITS),
        'p' | 'P' => Ok(skip_braced_escape(chars, index + ESCAPE_PREFIX_LENGTH)),
        'k' => Ok(skip_delimited_escape(
            chars,
            index + ESCAPE_PREFIX_LENGTH,
            '<',
            '>',
        )),
        'q' if unicode_sets => Ok(skip_braced_escape(chars, index + ESCAPE_PREFIX_LENGTH)),
        character => letter_escape_end(index, character),
    }
}

/// The index past a back-reference `\N` at `index`, which must name an existing group.
pub(super) fn backreference_end(chars: &[char], index: usize, capture_count: usize) -> Result<usize, String> {
    let end = (index + 1..chars.len())
        .find(|cursor| !chars[*cursor].is_ascii_digit())
        .unwrap_or(chars.len());
    let reference = chars[index + 1..end]
        .iter()
        .collect::<String>()
        .parse::<usize>()
        .unwrap_or(usize::MAX);
    if reference > capture_count {
        return Err(invalid_pattern());
    }
    Ok(end)
}

/// The index past a control escape `\cX` at `index`, whose letter must be ASCII.
pub(super) fn control_escape_end(chars: &[char], index: usize) -> Result<usize, String> {
    if !chars
        .get(index + ESCAPE_PREFIX_LENGTH)
        .is_some_and(|character| character.is_ascii_alphabetic())
    {
        return Err(invalid_pattern());
    }
    Ok(index + CONTROL_ESCAPE_LENGTH)
}

/// The index past a two-character escape of `character`, which an alphabetic escape must name a class or control of.
pub(super) fn letter_escape_end(index: usize, character: char) -> Result<usize, String> {
    if character.is_ascii_alphabetic()
        && !matches!(
            character,
            'b' | 'B' | 'f' | 'n' | 'r' | 't' | 'v' | 'd' | 'D' | 's' | 'S' | 'w' | 'W'
        )
    {
        return Err(invalid_pattern());
    }
    Ok(index + ESCAPE_PREFIX_LENGTH)
}

pub(super) fn validate_unicode_escape(chars: &[char], start: usize) -> Result<usize, String> {
    if chars.get(start) == Some(&'{') {
        let end = start
            + 1
            + chars[start + 1..]
                .iter()
                .position(|character| *character == '}')
                .ok_or_else(invalid_pattern)?;
        let digits = &chars[start + 1..end];
        if digits.is_empty() || !digits.iter().all(char::is_ascii_hexdigit) {
            return Err(invalid_pattern());
        }
        let value = digits.iter().collect::<String>();
        if u32::from_str_radix(&value, HEXADECIMAL_RADIX)
            .map_or(true, |codepoint| codepoint > MAX_UNICODE_CODEPOINT)
        {
            return Err(invalid_pattern());
        }
        return Ok(end + 1);
    }
    validate_fixed_hex_escape(chars, start, UNICODE_ESCAPE_DIGITS)
}

pub(super) fn validate_fixed_hex_escape(chars: &[char], start: usize, digits: usize) -> Result<usize, String> {
    let end = start.checked_add(digits).ok_or_else(invalid_pattern)?;
    let spelling = chars.get(start..end).ok_or_else(invalid_pattern)?;
    if !spelling.iter().all(char::is_ascii_hexdigit) {
        return Err(invalid_pattern());
    }
    Ok(end)
}

pub(super) fn skip_braced_escape(chars: &[char], start: usize) -> usize {
    if chars.get(start) != Some(&'{') {
        return start;
    }
    chars[start + 1..]
        .iter()
        .position(|character| *character == '}')
        .map_or(chars.len(), |offset| start + DELIMITER_PAIR_LENGTH + offset)
}

pub(super) fn skip_delimited_escape(chars: &[char], start: usize, open: char, close: char) -> usize {
    if chars.get(start) != Some(&open) {
        return start;
    }
    chars[start + 1..]
        .iter()
        .position(|character| *character == close)
        .map_or(chars.len(), |offset| start + DELIMITER_PAIR_LENGTH + offset)
}
