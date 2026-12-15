//! Source normalization and validation: the escapes and quantifiers the IR does not take as written.
use super::*;

pub fn validate_property_escapes(source: &str, flags: RegExpFlags) -> Result<(), RegExpError> {
    let allocator = oxc::allocator::Allocator::default();
    let source = normalize_new_unicode_scripts(source);
    validated_pattern(&allocator, &source, flags).map(|_| ())
}

/// The parser and the tree walk report the same exhaustion, distinct from invalid syntax.
pub(super) fn validated_pattern<'a>(
    allocator: &'a oxc::allocator::Allocator,
    source: &'a str,
    flags: RegExpFlags,
) -> Result<ast::Pattern<'a>, RegExpError> {
    let flags_text = flags.to_source_string();
    let parsed = LiteralParser::new(allocator, source, Some(&flags_text), Options::default())
        .parse()
        .map_err(|error| {
            if oxc::regular_expression::is_stack_exhaustion(&error) {
                RegExpError::StackExhausted
            } else {
                RegExpError::Syntax(error.to_string())
            }
        })?;
    stack::validate(&parsed)?;
    if contains_invalid_string_property(&parsed.body, flags) {
        return Err(RegExpError::Syntax("invalid regular expression property of strings".into()));
    }
    Ok(parsed)
}

pub(super) struct UnicodeScriptData {
    pub(super) aliases: [&'static str; 2],
    pub(super) ranges: &'static [(u32, u32)],
}

pub(super) const NEW_UNICODE_SCRIPTS: &[UnicodeScriptData] = &[
    UnicodeScriptData {
        aliases: ["Beria_Erfe", "Berf"],
        ranges: &[(0x16EA0, 0x16EB8), (0x16EBB, 0x16ED3)],
    },
    UnicodeScriptData {
        aliases: ["Sidetic", "Sidt"],
        ranges: &[(0x10940, 0x10959)],
    },
    UnicodeScriptData {
        aliases: ["Tai_Yo", "Tayo"],
        ranges: &[(0x1E6C0, 0x1E6DE), (0x1E6E0, 0x1E6F5), (0x1E6FE, 0x1E6FF)],
    },
    UnicodeScriptData {
        aliases: ["Tolong_Siki", "Tols"],
        ranges: &[(0x11DB0, 0x11DDB), (0x11DE0, 0x11DE9)],
    },
];

/// An escaped backslash before a braced quantifier, which the OXC parser misreads.
const DOUBLE_BACKSLASH_BRACE: &[u8] = b"\\\\{";
/// The width of a backslash escape: the backslash and the character it escapes.
const ESCAPE_LEN: usize = 2;
/// The grouping that avoids the OXC parser bug without changing the meaning.
const GROUPED_BACKSLASH: &str = r"(?:\\)";

/// Whether `bytes[index]` is `byte` and no backslash escapes it.
fn is_unescaped(bytes: &[u8], index: usize, byte: u8) -> bool {
    bytes[index] == byte && (index == 0 || bytes[index - 1] != b'\\')
}

/// The end of the braced quantifier that follows `\\` at `index`, if there is one.
fn escaped_quantifier_end(bytes: &[u8], index: usize) -> Option<usize> {
    let start = index + DOUBLE_BACKSLASH_BRACE.len();
    if bytes.get(index..start) != Some(DOUBLE_BACKSLASH_BRACE) {
        return None;
    }
    braced_quantifier_end(bytes, start)
}

/// The index after the byte or escape at `index`.
fn next_index(bytes: &[u8], index: usize) -> usize {
    if bytes[index] == b'\\' {
        (index + ESCAPE_LEN).min(bytes.len())
    } else {
        index + 1
    }
}

pub(super) fn normalize_escaped_backslash_quantifiers(source: &str) -> std::borrow::Cow<'_, str> {
    let bytes = source.as_bytes();
    let mut normalized = String::with_capacity(source.len());
    let mut copied_until = 0;
    let mut index = 0;
    let mut in_class = false;
    while index < bytes.len() {
        if is_unescaped(bytes, index, b'[') {
            in_class = true;
        } else if in_class && is_unescaped(bytes, index, b']') {
            in_class = false;
        }
        let quantifier = if in_class {
            None
        } else {
            escaped_quantifier_end(bytes, index)
        };
        match quantifier {
            Some(end) => {
                normalized.push_str(&source[copied_until..index]);
                normalized.push_str(GROUPED_BACKSLASH);
                normalized.push_str(&source[index + ESCAPE_LEN..end]);
                copied_until = end;
                index = end;
            }
            None => index = next_index(bytes, index),
        }
    }
    if copied_until == 0 {
        std::borrow::Cow::Borrowed(source)
    } else {
        normalized.push_str(&source[copied_until..]);
        std::borrow::Cow::Owned(normalized)
    }
}

pub(super) fn braced_quantifier_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut index = start;
    let minimum_start = index;
    while bytes.get(index).is_some_and(u8::is_ascii_digit) {
        index += 1;
    }
    if index == minimum_start {
        return None;
    }
    if bytes.get(index) == Some(&b',') {
        index += 1;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
    }
    (bytes.get(index) == Some(&b'}')).then_some(index + 1)
}

pub(super) fn normalize_control_letter_escapes(source: &str) -> std::borrow::Cow<'_, str> {
    if !source.contains("\\c") {
        return std::borrow::Cow::Borrowed(source);
    }
    use std::fmt::Write;
    let mut normalized = String::with_capacity(source.len());
    let mut characters = source.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\' {
            if let Some(escaped) = characters.next() {
                if escaped == 'c' && characters.peek().is_some_and(char::is_ascii_alphabetic) {
                    let letter = characters.next().unwrap();
                    let value = u32::from(letter) & CONTROL_CODE_MASK;
                    // The pinned OXC parser splits class control escapes;
                    // this equivalent spelling also preserves range endpoints.
                    write!(&mut normalized, "\\x{value:02X}").unwrap();
                } else {
                    normalized.push(character);
                    normalized.push(escaped);
                }
                continue;
            }
        }
        normalized.push(character);
    }
    std::borrow::Cow::Owned(normalized)
}

pub(super) fn normalize_new_unicode_scripts(pattern: &str) -> std::borrow::Cow<'_, str> {
    if !pattern.contains("\\p{") && !pattern.contains("\\P{") {
        return std::borrow::Cow::Borrowed(pattern);
    }

    let mut normalized = None;
    for script in NEW_UNICODE_SCRIPTS {
        if script.aliases.iter().any(|alias| pattern.contains(alias)) {
            replace_script_properties(&mut normalized, pattern, script);
        }
    }
    normalized.map_or_else(
        || std::borrow::Cow::Borrowed(pattern),
        std::borrow::Cow::Owned,
    )
}

/// Rewrites each `\p{..}` and `\P{..}` escape that names one of `script`'s aliases as a class of
/// its ranges, or the class's negation, into `normalized` (copied from `pattern` on first use).
fn replace_script_properties(
    normalized: &mut Option<String>,
    pattern: &str,
    script: &UnicodeScriptData,
) {
    let (positive_class, negative_class) = script_classes(script.ranges);
    for value in script.aliases {
        for property in ["Script", "sc", "Script_Extensions", "scx"] {
            for (escape, class) in [("p", &positive_class), ("P", &negative_class)] {
                let needle = format!(r"\{escape}{{{property}={value}}}");
                let current = normalized.as_deref().unwrap_or(pattern);
                if current.contains(&needle) {
                    let current = normalized.get_or_insert_with(|| pattern.to_owned());
                    *current = current.replace(&needle, class);
                }
            }
        }
    }
}

/// The class of `ranges` and its negation, as pattern text.
fn script_classes(ranges: &[(u32, u32)]) -> (String, String) {
    let ranges = ranges
        .iter()
        .map(|(start, end)| {
            if start == end {
                format!(r"\u{{{start:X}}}")
            } else {
                format!(r"\u{{{start:X}}}-\u{{{end:X}}}")
            }
        })
        .collect::<String>();
    (format!("[{ranges}]"), format!("[^{ranges}]"))
}

pub(super) fn contains_invalid_string_property(
    disjunction: &ast::Disjunction<'_>,
    flags: RegExpFlags,
) -> bool {
    disjunction.body.iter().any(|alternative| {
        alternative
            .body
            .iter()
            .any(|term| term_contains_invalid_string_property(term, flags))
    })
}

/// Whether a property escape of strings is invalid under `flags`: `u` rejects it, and `v` rejects
/// its negation.
fn invalid_string_property(strings: bool, name: &str, negative: bool, flags: RegExpFlags) -> bool {
    let is_string = strings || is_string_property(name);
    is_string && (flags.contains(RegExpFlags::UNICODE) && !flags.contains(RegExpFlags::UNICODE_SETS) || flags.contains(RegExpFlags::UNICODE_SETS) && negative)
}

pub(super) fn term_contains_invalid_string_property(term: &ast::Term<'_>, flags: RegExpFlags) -> bool {
    match term {
        ast::Term::UnicodePropertyEscape(property) => {
            invalid_string_property(property.strings, &property.name, property.negative, flags)
        }
        ast::Term::CharacterClass(class) => class_contains_invalid_string_property(class, flags),
        ast::Term::CapturingGroup(group) => contains_invalid_string_property(&group.body, flags),
        ast::Term::IgnoreGroup(group) => contains_invalid_string_property(&group.body, flags),
        ast::Term::LookAroundAssertion(assertion) => {
            contains_invalid_string_property(&assertion.body, flags)
        }
        ast::Term::Quantifier(quantifier) => {
            term_contains_invalid_string_property(&quantifier.body, flags)
        }
        _ => false,
    }
}

pub(super) fn class_contains_invalid_string_property(
    class: &ast::CharacterClass<'_>,
    flags: RegExpFlags,
) -> bool {
    class.body.iter().any(|item| match item {
        ast::CharacterClassContents::UnicodePropertyEscape(property) => {
            let is_string = property.strings || is_string_property(&property.name);
            is_string
                && (flags.contains(RegExpFlags::UNICODE) && !flags.contains(RegExpFlags::UNICODE_SETS) || flags.contains(RegExpFlags::UNICODE_SETS) && property.negative)
        }
        ast::CharacterClassContents::NestedCharacterClass(nested) => {
            class_contains_invalid_string_property(nested, flags)
        }
        _ => false,
    })
}

