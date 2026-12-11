const HEX_ESCAPE_DIGITS: usize = 2;
/// Escape and group-opener widths in bytes: `\X`, `\cX`, `\p{`, `(?<=` and `(?=`.
const ESCAPE_PREFIX_LENGTH: usize = 2;
const CONTROL_ESCAPE_LENGTH: usize = 3;
const BRACED_ESCAPE_PREFIX_LENGTH: usize = 3;
const LOOKBEHIND_OPEN_LENGTH: usize = 4;
const LOOKAHEAD_OPEN_LENGTH: usize = 3;
use quench_regexp::UNICODE_ESCAPE_DIGITS;
const MAX_UNICODE_CODEPOINT: u32 = char::MAX as u32;
#[path = "regexp/classes.rs"]
mod classes;
#[path = "regexp/groups.rs"]
mod groups;
#[path = "regexp/quantifiers.rs"]
mod quantifiers;
use classes::{is_character_class_escape, validate_unicode_class_ranges};
use groups::{
    GroupAlternative, GroupOccurrence, find_close_bracket, group_name_at, validate_named_groups,
};
use quantifiers::{
    is_atom_terminator, is_closed_decimal_quantifier, is_decimal_quantifier,
    validate_initial_quantifier,
};

/// A pattern's early errors: those its parse finds (`quench_regexp::validate_property_escapes`)
/// and those of its text (`validate_pattern_text`).
pub(crate) fn validate_pattern(pattern: &str, flags: &str) -> Result<(), String> {
    quench_regexp::validate_property_escapes(pattern, flags)?;
    validate_pattern_text(pattern, flags)
}

/// The early errors `validate_pattern` finds in a pattern's text beyond its parse, for a
/// pattern whose matcher compilation parses it with the same checks
/// (`quench_regexp::Regex::with_flags`).
pub(crate) fn validate_pattern_text(pattern: &str, flags: &str) -> Result<(), String> {
    validate_initial_quantifier(pattern)?;
    validate_braced_quantifier(pattern)?;
    validate_quantified_assertions(pattern, flags.contains('u') || flags.contains('v'))?;
    let unicode = flags.contains('u') || flags.contains('v');
    if unicode {
        validate_unicode_escapes(pattern, flags.contains('v'))?;
        validate_unicode_quantifier_braces(pattern, flags.contains('v'))?;
        validate_unicode_class_ranges(pattern, flags.contains('v'))?;
    }
    validate_named_groups(pattern, unicode)
}

fn validate_unicode_escapes(pattern: &str, unicode_sets: bool) -> Result<(), String> {
    let chars: Vec<char> = pattern.chars().collect(); // AUDIT(TOD-2545 #11) open work order (do it, then delete this comment; never delete it unfixed): move the escape-width and offset literals (2,3,4, escape prefixes) into one named const table in this file and use it at each site.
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
fn escape_end(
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
fn backreference_end(chars: &[char], index: usize, capture_count: usize) -> Result<usize, String> {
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
fn control_escape_end(chars: &[char], index: usize) -> Result<usize, String> {
    if !chars
        .get(index + ESCAPE_PREFIX_LENGTH)
        .is_some_and(|character| character.is_ascii_alphabetic())
    {
        return Err(invalid_pattern());
    }
    Ok(index + CONTROL_ESCAPE_LENGTH)
}

/// The index past a two-character escape of `character`, which an alphabetic escape must name a class or control of.
fn letter_escape_end(index: usize, character: char) -> Result<usize, String> {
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

fn validate_unicode_escape(chars: &[char], start: usize) -> Result<usize, String> {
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
        if u32::from_str_radix(&value, 16)
            .map_or(true, |codepoint| codepoint > MAX_UNICODE_CODEPOINT)
        {
            return Err(invalid_pattern());
        }
        return Ok(end + 1);
    }
    validate_fixed_hex_escape(chars, start, UNICODE_ESCAPE_DIGITS)
}

fn validate_fixed_hex_escape(chars: &[char], start: usize, digits: usize) -> Result<usize, String> {
    let end = start.checked_add(digits).ok_or_else(invalid_pattern)?;
    let spelling = chars.get(start..end).ok_or_else(invalid_pattern)?;
    if !spelling.iter().all(char::is_ascii_hexdigit) {
        return Err(invalid_pattern());
    }
    Ok(end)
}

fn skip_braced_escape(chars: &[char], start: usize) -> usize {
    if chars.get(start) != Some(&'{') {
        return start;
    }
    chars[start + 1..]
        .iter()
        .position(|character| *character == '}')
        .map_or(chars.len(), |offset| start + 2 + offset)
}

fn skip_delimited_escape(chars: &[char], start: usize, open: char, close: char) -> usize {
    if chars.get(start) != Some(&open) {
        return start;
    }
    chars[start + 1..]
        .iter()
        .position(|character| *character == close)
        .map_or(chars.len(), |offset| start + 2 + offset)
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
        let quantifies_escaped_backslash =
            brace >= 2 && bytes[brace - 1] == b'\\' && bytes[brace - 2] == b'\\';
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
    while index + 2 < bytes.len() {
        index = match bytes[index] {
            b'\\' => index + 2,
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
    let lookbehind =
        bytes[index..].starts_with(b"(?<") && matches!(bytes.get(index + 3), Some(b'=' | b'!'));
    let lookahead = unicode
        && bytes[index..].starts_with(b"(?")
        && matches!(bytes.get(index + 2), Some(b'=' | b'!'));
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
            b'\\' => index += 2,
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
            index += 2;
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
            b'\\' => index += 2,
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
            bytes.get(open + 2) == Some(&b'<') && !matches!(bytes.get(open + 3), Some(b'=' | b'!'))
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
            b'\\' => index += 2,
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
            b'\\' => index += 2,
            b']' => return index,
            _ => index += 1,
        }
    }
    bytes.len()
}

fn set_escape_ends_at(bytes: &[u8], end: usize) -> bool {
    end >= 2 && bytes[end - 2] == b'\\' && is_character_class_escape(bytes[end - 1])
}

fn named_group_occurrences(pattern: &str) -> Result<Vec<GroupOccurrence>, String> {
    let bytes = pattern.as_bytes();
    let mut stack = vec![GroupAlternative { id: 0, branch: 0 }];
    let mut occurrences = Vec::new();
    let mut next_id = 1;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index = index.saturating_add(2),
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
        || rest
            .as_bytes()
            .get(2)
            .is_some_and(|byte| matches!(byte, b'=' | b'!'))
    {
        return Ok(None);
    }
    let start = open + 3;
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
            index = index.saturating_add(2);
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
        let start = index + found + 3;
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
        if bytes.get(escape + 2) != Some(&b'<') {
            return Err(invalid_pattern());
        }
        let start = escape + 3;
        let name = group_name_at(pattern, start)?;
        if !names.iter().any(|existing| existing == name) {
            return Err(invalid_pattern());
        }
        cursor = find_close_bracket(pattern, start).ok_or_else(invalid_pattern)? + 1;
    }
    Ok(())
}
