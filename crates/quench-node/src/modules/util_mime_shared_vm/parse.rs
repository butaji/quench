//! The MIME grammar: HTTP token and quoted-string characters, the type and subtype split and
//! the parameter list (`parseTypeAndSubtype` and `MIMEParams#parse`).
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// `NOT_HTTP_TOKEN_CODE_POINT`'s complement.
pub(super) fn token(character: char) -> bool {
    character.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(character)
}

/// `NOT_HTTP_QUOTED_STRING_CODE_POINT`'s complement.
pub(super) fn quoted_string(character: char) -> bool {
    matches!(character, '\t' | ' '..='~' | '\u{80}'..='\u{ff}')
}

/// The UTF-16 index of the first character failing `valid`.
pub(super) fn invalid_index(text: &str, valid: fn(char) -> bool) -> Option<usize> {
    let position = text.find(|character: char| !valid(character))?;
    Some(crate::modules::util_inspect_shared_vm::js_length(
        &text[..position],
    ))
}

fn trim_end(text: &str) -> &str {
    text.trim_end_matches(WHITESPACE)
}

/// `ERR_INVALID_MIME_SYNTAX`.
pub(super) fn syntax_error(
    c: &mut Context<'_>,
    production: &str,
    text: &str,
    index: Option<usize>,
) -> Result<RootedError, RootedError> {
    let at = index
        .map(|index| format!(" at {index}"))
        .unwrap_or_default();
    let message = format!("The MIME syntax for a {production} in \"{text}\" is invalid{at}");
    Ok(throw_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_MIME_SYNTAX,
        &message,
    ))
}

/// `parseTypeAndSubtype`: the lowercase type and subtype and where the parameters start.
pub(super) fn parse_type(
    text: &str,
) -> Result<(String, String, usize), (&'static str, Option<usize>)> {
    let start = leading_whitespace(text);
    let type_end = text[start..].find('/').map(|end| end + start);
    let raw_type = &text[start..type_end.unwrap_or(text.len())];
    let invalid = invalid_index(raw_type, token);
    let Some(type_end) = type_end.filter(|_| !raw_type.is_empty() && invalid.is_none()) else {
        return Err(("type", invalid));
    };
    let subtype_start = type_end + 1;
    let subtype_end = text[subtype_start..]
        .find(';')
        .map(|end| end + subtype_start);
    let raw_subtype = &text[subtype_start..subtype_end.unwrap_or(text.len())];
    let parameters = subtype_end.map_or(text.len(), |end| end + 1);
    let subtype = trim_end(raw_subtype);
    let invalid = invalid_index(subtype, token);
    if subtype.is_empty() || invalid.is_some() {
        return Err(("subtype", invalid));
    }
    Ok((
        raw_type.to_ascii_lowercase(),
        subtype.to_ascii_lowercase(),
        parameters,
    ))
}

/// `removeBackslashes`.
fn remove_backslashes(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\' {
            if let Some(next) = characters.next() {
                result.push(next);
                continue;
            }
        }
        result.push(character);
    }
    result
}

/// `QUOTED_VALUE_PATTERN` on the text after an opening quote: the value's text (without a
/// closing quote or a trailing lone backslash), how much it consumed, and whether it ended
/// on a lone backslash.
fn quoted_value(text: &str) -> (&str, usize, bool) {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if index + 1 == bytes.len() => return (&text[..index], index + 1, true),
            b'\\' => index += 1 + text[index + 1..].chars().next().map_or(0, char::len_utf8),
            b'"' => return (&text[..index], index + 1, false),
            _ => index += text[index..].chars().next().map_or(1, char::len_utf8),
        }
    }
    (text, text.len(), false)
}

/// The number of leading HTTP whitespace bytes of `text`.
fn leading_whitespace(text: &str) -> usize {
    text.len() - text.trim_start_matches(WHITESPACE).len()
}

/// `MIMEParams#parse`: valid, first-seen parameters in order.
pub(super) fn parse_params(source: &str) -> Pairs {
    let mut pairs: Pairs = Vec::new();
    let end = trim_end(source).len();
    let mut position = 0;
    while position < end {
        position += leading_whitespace(&source[position..]);
        let (name, name_end) = parse_name(source, position);
        position = name_end;
        if position < end {
            let terminator = source.as_bytes()[position];
            position += 1;
            if terminator == b';' {
                continue;
            }
        }
        if position >= end {
            break;
        }
        let (value, value_end) = parse_value(source, position);
        position = value_end;
        let Some(value) = value else {
            continue;
        };
        if admissible(&name, &value, &pairs) {
            pairs.push((name, value));
        }
        position += 1;
    }
    pairs
}

/// The lowercase name at `position`, and where it ends: the next `;` or `=`.
fn parse_name(source: &str, position: usize) -> (String, usize) {
    let name_end = source[position..]
        .find([';', '='])
        .map_or(source.len(), |found| found + position);
    (source[position..name_end].to_ascii_lowercase(), name_end)
}

/// The value at `position`: a quoted string, or the raw text up to the next `;`, trimmed. A
/// blank raw value is `None`; the second item is where parsing resumes.
fn parse_value(source: &str, position: usize) -> (Option<String>, usize) {
    if source.as_bytes()[position] == b'"' {
        let start = position + 1;
        let (inside, consumed, dangling) = quoted_value(&source[start..]);
        let mut value = remove_backslashes(inside);
        if dangling {
            value.push('\\');
        }
        return (Some(value), start + consumed);
    }
    let value_end = source[position..]
        .find(';')
        .map_or(source.len(), |found| found + position);
    let trimmed = trim_end(&source[position..value_end]);
    let value = (!trimmed.is_empty()).then(|| trimmed.to_owned());
    (value, value_end)
}

/// Whether a parameter is admissible: a token name, a quoted-string value, and a name not yet
/// present.
fn admissible(name: &str, value: &str, pairs: &Pairs) -> bool {
    !name.is_empty()
        && name.chars().all(token)
        && value.chars().all(quoted_string)
        && !pairs.iter().any(|(existing, _)| *existing == name)
}
