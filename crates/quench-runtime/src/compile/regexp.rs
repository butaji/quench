use crate::units::HEXADECIMAL_RADIX;
use quench_regexp::{RegExpError, RegExpFlags, UNICODE_ESCAPE_DIGITS};
const MAX_UNICODE_CODEPOINT: u32 = char::MAX as u32;
#[path = "regexp/classes.rs"]
mod classes;
#[path = "regexp/escapes.rs"]
mod escapes;
use escapes::*;
#[path = "regexp/groups.rs"]
mod groups;
#[path = "regexp/quantifiers.rs"]
mod quantifiers;
#[path = "regexp/widths.rs"]
mod widths;
use classes::{is_character_class_escape, validate_unicode_class_ranges};
use groups::{
    GroupAlternative, GroupOccurrence, find_close_bracket, group_name_at, validate_named_groups,
};
use quantifiers::{
    is_atom_terminator, is_closed_decimal_quantifier, is_decimal_quantifier,
    validate_initial_quantifier,
};
use widths::*;

/// A pattern's early errors: those its parse finds (`quench_regexp::validate_property_escapes`)
/// and those of its text (`validate_pattern_text`).
pub(crate) fn validate_pattern(pattern: &str, flags: RegExpFlags) -> Result<(), RegExpError> {
    quench_regexp::validate_property_escapes(pattern, flags)?;
    Ok(validate_pattern_text(pattern, flags)?)
}

/// The early errors `validate_pattern` finds in a pattern's text beyond its parse, for a
/// pattern whose matcher compilation parses it with the same checks
/// (`quench_regexp::Regex::with_flags`).
pub(crate) fn validate_pattern_text(pattern: &str, flags: RegExpFlags) -> Result<(), String> {
    let unicode = flags.unicode_mode();
    let unicode_sets = flags.contains(RegExpFlags::UNICODE_SETS);
    validate_initial_quantifier(pattern)?;
    validate_braced_quantifier(pattern)?;
    validate_quantified_assertions(pattern, unicode)?;
    if unicode {
        validate_unicode_escapes(pattern, unicode_sets)?;
        validate_unicode_quantifier_braces(pattern, unicode_sets)?;
        validate_unicode_class_ranges(pattern, unicode_sets)?;
    }
    validate_named_groups(pattern, unicode)
}

fn validate_braced_quantifier(pattern: &str) -> Result<(), String> {
    let bytes = pattern.as_bytes();
    let mut index = 0;
    while let Some(found) = pattern[index..].find('{') {
        let brace = index + found;
        if !is_decimal_quantifier(&pattern[brace..]) {
            index = brace + 1;
            continue;
        }
        let quantifies_escaped_backslash = brace >= ESCAPE_PREFIX_LENGTH
            && bytes[brace - 1] == b'\\'
            && bytes[brace - ESCAPE_PREFIX_LENGTH] == b'\\';
        if (brace == 0 || (is_atom_terminator(bytes[brace - 1]) && !quantifies_escaped_backslash))
            && bytes[brace..].contains(&b'}')
        {
            return Err(invalid_pattern());
        }
        index = brace + 1;
    }
    Ok(())
}

fn validate_quantified_assertions(pattern: &str, unicode: bool) -> Result<(), String> {
    let bytes = pattern.as_bytes();
    let mut index = 0;
    while index + LOOKAHEAD_OPEN_LENGTH <= bytes.len() {
        index = match bytes[index] {
            b'\\' => index + ESCAPE_PREFIX_LENGTH,
            b'[' => character_class_end(bytes, index + 1).saturating_add(1),
            _ => assertion_end(pattern, index, unicode)?,
        };
    }
    Ok(())
}

/// The index past the group at `index` when it is a lookaround, which no quantifier may follow;
/// `index + 1` otherwise.
fn assertion_end(pattern: &str, index: usize, unicode: bool) -> Result<usize, String> {
    let bytes = pattern.as_bytes();
    let lookbehind = bytes[index..].starts_with(b"(?<")
        && matches!(
            bytes.get(index + LOOKBEHIND_PREFIX_LENGTH),
            Some(b'=' | b'!')
        );
    let lookahead = unicode
        && bytes[index..].starts_with(b"(?")
        && matches!(
            bytes.get(index + LOOKAHEAD_PREFIX_LENGTH),
            Some(b'=' | b'!')
        );
    if !lookbehind && !lookahead {
        return Ok(index + 1);
    }
    let body_start = if lookbehind {
        index + LOOKBEHIND_OPEN_LENGTH
    } else {
        index + LOOKAHEAD_OPEN_LENGTH
    };
    let Some(close) = matching_group_end(pattern, body_start) else {
        return Ok(body_start);
    };
    if bytes
        .get(close + 1)
        .is_some_and(|next| matches!(next, b'?' | b'*' | b'+' | b'{'))
    {
        return Err(invalid_pattern());
    }
    Ok(close + 1)
}

fn matching_group_end(pattern: &str, start: usize) -> Option<usize> {
    let bytes = pattern.as_bytes();
    let mut depth = 1usize;
    let mut index = start;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += ESCAPE_PREFIX_LENGTH,
            b'(' => {
                depth += 1;
                index += 1;
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    None
}

fn invalid_pattern() -> String {
    "SyntaxError: invalid regular expression".into()
}

fn has_named_backreference_escape(pattern: &str) -> bool {
    let bytes = pattern.as_bytes();
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index] == b'\\' {
            if bytes[index + 1] == b'k' {
                return true;
            }
            index += ESCAPE_PREFIX_LENGTH;
        } else {
            index += 1;
        }
    }
    false
}

fn pattern_capture_count(pattern: &str) -> usize {
    let bytes = pattern.as_bytes();
    let mut in_class = false;
    let mut count = 0;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += ESCAPE_PREFIX_LENGTH,
            b'[' => {
                in_class = true;
                index += 1;
            }
            b']' => {
                in_class = false;
                index += 1;
            }
            b'(' if !in_class && is_capturing_group(bytes, index) => {
                count += 1;
                index += 1;
            }
            _ => index += 1,
        }
    }
    count
}

fn is_capturing_group(bytes: &[u8], open: usize) -> bool {
    match bytes.get(open + 1) {
        Some(b'?') => {
            bytes.get(open + LOOKAHEAD_PREFIX_LENGTH) == Some(&b'<')
                && !matches!(
                    bytes.get(open + LOOKBEHIND_PREFIX_LENGTH),
                    Some(b'=' | b'!')
                )
        }
        _ => true,
    }
}

/// Whether the escape at `index` is a braced one (`\u{`, `\p{`, `\P{`, or `\q{` in unicode sets).
fn is_braced_escape(bytes: &[u8], index: usize, unicode_sets: bool) -> bool {
    let named = matches!(bytes.get(index + 1), Some(b'u' | b'p' | b'P'))
        || unicode_sets && bytes.get(index + 1) == Some(&b'q');
    named && bytes.get(index + ESCAPE_PREFIX_LENGTH) == Some(&b'{')
}

/// The index past the braced escape at `index`, at its closing brace or the pattern's end.
fn braced_escape_end(pattern: &str, index: usize) -> usize {
    pattern[index + BRACED_ESCAPE_PREFIX_LENGTH..]
        .find('}')
        .map_or(pattern.len(), |offset| {
            index + BRACED_ESCAPE_PREFIX_LENGTH + offset + 1
        })
}

fn validate_unicode_quantifier_braces(pattern: &str, unicode_sets: bool) -> Result<(), String> {
    let bytes = pattern.as_bytes();
    let mut in_class = false;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if is_braced_escape(bytes, index, unicode_sets) => {
                index = braced_escape_end(pattern, index);
            }
            b'\\' => index += ESCAPE_PREFIX_LENGTH,
            b'[' => {
                in_class = true;
                index += 1;
            }
            b']' => {
                in_class = false;
                index += 1;
            }
            b'{' if !in_class => {
                if !is_closed_decimal_quantifier(&pattern[index..]) {
                    return Err(invalid_pattern());
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    Ok(())
}

fn character_class_end(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += ESCAPE_PREFIX_LENGTH,
            b']' => return index,
            _ => index += 1,
        }
    }
    bytes.len()
}

fn set_escape_ends_at(bytes: &[u8], end: usize) -> bool {
    end >= ESCAPE_PREFIX_LENGTH
        && bytes[end - ESCAPE_PREFIX_LENGTH] == b'\\'
        && is_character_class_escape(bytes[end - 1])
}

fn named_group_occurrences(pattern: &str) -> Result<Vec<GroupOccurrence>, String> {
    let bytes = pattern.as_bytes();
    let mut stack = vec![GroupAlternative { id: 0, branch: 0 }];
    let mut occurrences = Vec::new();
    let mut next_id = 1;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index = index.saturating_add(ESCAPE_PREFIX_LENGTH),
            b'[' => index = skip_character_class(bytes, index),
            b'|' => {
                if let Some(frame) = stack.last_mut() {
                    frame.branch = frame.branch.saturating_add(1);
                }
                index += 1;
            }
            b'(' => {
                if let Some(name) = named_group_name(pattern, index)? {
                    let path = stack.iter().map(|frame| (frame.id, frame.branch)).collect();
                    occurrences.push((name, path));
                }
                stack.push(GroupAlternative {
                    id: next_id,
                    branch: 0,
                });
                next_id += 1;
                index += 1;
            }
            b')' => {
                if stack.len() > 1 {
                    stack.pop();
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    Ok(occurrences)
}

fn named_group_name(pattern: &str, open: usize) -> Result<Option<String>, String> {
    let Some(rest) = pattern.get(open + 1..) else {
        return Ok(None);
    };
    if !rest.starts_with("?<")
        || pattern
            .as_bytes()
            .get(open + LOOKBEHIND_PREFIX_LENGTH)
            .is_some_and(|byte| matches!(byte, b'=' | b'!'))
    {
        return Ok(None);
    }
    let start = open + LOOKBEHIND_PREFIX_LENGTH;
    let close = pattern[start..]
        .find('>')
        .map(|offset| start + offset)
        .ok_or_else(invalid_pattern)?;
    Ok(Some(pattern[start..close].to_owned()))
}

fn skip_character_class(bytes: &[u8], mut index: usize) -> usize {
    index += 1;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index = index.saturating_add(ESCAPE_PREFIX_LENGTH);
        } else if bytes[index] == b']' {
            return index + 1;
        } else {
            index += 1;
        }
    }
    index
}

fn collect_group_names(pattern: &str) -> Result<Option<Vec<String>>, String> {
    let mut index = 0;
    let mut names = Vec::new();
    while let Some(found) = pattern[index..].find("(?<") {
        let start = index + found + LOOKBEHIND_PREFIX_LENGTH;
        let Some(head) = pattern.as_bytes().get(start) else {
            return Ok(None);
        };
        if matches!(head, b'=' | b'!') {
            index = start + 1;
            continue;
        }
        let name = group_name_at(pattern, start)?;
        names.push(name.to_owned());
        index = find_close_bracket(pattern, start).ok_or_else(invalid_pattern)? + 1;
    }
    Ok(Some(names))
}

fn validate_group_references(pattern: &str, names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    let bytes = pattern.as_bytes();
    let mut cursor = 0;
    while let Some(found) = pattern[cursor..].find("\\k") {
        let escape = cursor + found;
        if bytes.get(escape + ESCAPE_PREFIX_LENGTH) != Some(&b'<') {
            return Err(invalid_pattern());
        }
        let start = escape + NAMED_REFERENCE_PREFIX_LENGTH;
        let name = group_name_at(pattern, start)?;
        if !names.iter().any(|existing| existing == name) {
            return Err(invalid_pattern());
        }
        cursor = find_close_bracket(pattern, start).ok_or_else(invalid_pattern)? + 1;
    }
    Ok(())
}
