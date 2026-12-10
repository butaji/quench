use super::*;

pub(in crate::compile) fn block_early_error(program: &Program<'_>, strict: bool) -> Option<String> {
    validate_nested(&program.body, strict)
}

pub(in crate::compile) enum RegExpEarlyError {
    Syntax(String),
    StackExhausted,
}

/// The early error of the last regular expression literal of `parsed` that has one, found
/// from the literals the parser listed (`ParserReturn::regexp_literals`), lazily parsed
/// bodies' included.
pub(in crate::compile) fn regexp_early_error(
    parsed: &oxc_parser::ParserReturn<'_>,
) -> Option<RegExpEarlyError> {
    let text = parsed.program.source_text;
    parsed
        .regexp_literals
        .iter()
        .filter_map(|span| {
            crate::compile::regexp_memo::checked(
                text.get(span.start as usize..span.end as usize)?,
                regexp_literal_error_uncached,
            )
        })
        .next_back()
}

pub(super) fn regexp_literal_error_uncached(text: &str) -> Option<RegExpEarlyError> {
    let separator = text.rfind('/')?;
    let pattern = text.get(1..separator)?;
    let flags = &text[separator + 1..];
    if let Err(error) = validate_modifier_groups(pattern, flags.contains('v')) {
        return Some(RegExpEarlyError::Syntax(error));
    }
    let error = crate::compile::regexp::validate_pattern(pattern, flags).err()?;
    Some(if quench_regexp::is_stack_exhaustion_message(&error) {
        RegExpEarlyError::StackExhausted
    } else {
        RegExpEarlyError::Syntax(error)
    })
}

/// V8's report for a regular expression whose modifier flags are malformed.
pub(super) const INVALID_MODIFIERS_MESSAGE: &str =
    "SyntaxError: invalid regular expression modifiers";

/// Validate `(?flags-flags:...)` groups. A character class is atoms, never groups:
/// `[(?-i)]` is a class of `(`, `?`-`i` and `)`. Classes nest only under the `v` flag.
pub(super) fn validate_modifier_groups(pattern: &str, nested_classes: bool) -> Result<(), String> {
    let bytes = pattern.as_bytes();
    let mut index = 0;
    let mut class_depth = 0usize;
    while index + 1 < bytes.len() {
        if bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if class_depth > 0 {
            match bytes[index] {
                b']' => class_depth -= 1,
                b'[' if nested_classes => class_depth += 1,
                _ => {}
            }
            index += 1;
            continue;
        }
        if bytes[index] == b'[' {
            class_depth = 1;
            index += 1;
            continue;
        }
        if bytes[index] != b'(' || bytes[index + 1] != b'?' {
            index += 1;
            continue;
        }
        let start = index + 2;
        match bytes.get(start).copied() {
            Some(b'=' | b'!') => index = start + 1,
            Some(b':' | b'>') => index = start,
            Some(b'<') => {
                index = pattern[start..]
                    .find('>')
                    .map_or(start + 1, |close| start + close + 1);
            }
            Some(_) => index = validate_modifier_group(pattern, start)?,
            None => return Ok(()),
        }
    }
    Ok(())
}

pub(super) fn validate_modifier_group(pattern: &str, start: usize) -> Result<usize, String> {
    let bytes = pattern.as_bytes();
    let (enable, mut cursor) = read_modifier_flags(bytes, start)?;
    let disable = if bytes.get(cursor) == Some(&b'-') {
        cursor += 1;
        let (flags, after) = read_modifier_flags(bytes, cursor)?;
        cursor = after;
        flags
    } else {
        String::new()
    };
    if bytes.get(cursor) != Some(&b':')
        || enable.is_empty() && disable.is_empty()
        || !valid_modifier_flags(&enable, enable.is_empty())
        || !valid_modifier_flags(&disable, disable.is_empty())
        || enable.chars().any(|flag| disable.contains(flag))
    {
        return Err(INVALID_MODIFIERS_MESSAGE.into());
    }
    Ok(cursor)
}

pub(super) fn read_modifier_flags(bytes: &[u8], start: usize) -> Result<(String, usize), String> {
    let mut end = start;
    while end < bytes.len() && !matches!(bytes[end], b':' | b'-' | b')') {
        end += 1;
    }
    let flags = std::str::from_utf8(&bytes[start..end])
        .map_err(|_| INVALID_MODIFIERS_MESSAGE.to_owned())?;
    Ok((flags.to_owned(), end))
}

pub(super) fn valid_modifier_flags(flags: &str, allow_empty: bool) -> bool {
    if flags.is_empty() {
        return allow_empty;
    }
    let mut seen = FxHashSet::default();
    flags
        .chars()
        .all(|flag| matches!(flag, 'i' | 'm' | 's') && seen.insert(flag))
}
