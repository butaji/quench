//! The source text of a RegExp: the parser source of a pattern and the escaped `source` of a RegExp object.

use super::*;

pub(super) fn regexp_parser_source(
    source: &JsString,
    unicode: bool,
) -> Result<std::borrow::Cow<'_, str>, JsError> {
    let needs_projection = if unicode {
        char::decode_utf16(source.units().iter()).any(|character| character.is_err())
    } else {
        source
            .units()
            .iter()
            .any(|unit| (HIGH_SURROGATE_START..=LOW_SURROGATE_END).contains(&unit))
    };
    if !needs_projection {
        return Ok(std::borrow::Cow::Borrowed(source.host_string()));
    }
    use std::fmt::Write;
    let mut projected = String::with_capacity(source.host_string().len());
    let mut escaped = false;
    for character in char::decode_utf16(source.units().iter()) {
        match character {
            Ok(character) if unicode || character.len_utf16() == 1 => {
                projected.push(character);
                escaped = character == '\\' && !escaped;
            }
            character => {
                if escaped {
                    if unicode {
                        return Err(JsError("SyntaxError: invalid identity escape".into()));
                    }
                    projected.pop();
                }
                const MAX_CODE_POINT_UNITS: usize = char::MAX.len_utf16();
                let mut buffer = [0; MAX_CODE_POINT_UNITS];
                let units = match character {
                    Ok(character) => character.encode_utf16(&mut buffer),
                    Err(error) => {
                        buffer[0] = error.unpaired_surrogate();
                        &mut buffer[..1]
                    }
                };
                for unit in units {
                    if unicode {
                        // Braces prevent raw/escaped surrogate merging.
                        write!(&mut projected, "\\u{{{unit:X}}}").unwrap();
                    } else {
                        // Legacy quantifiers bind to one UTF-16 unit.
                        write!(&mut projected, "\\u{unit:04X}").unwrap();
                    }
                }
                escaped = false;
            }
        }
    }
    Ok(std::borrow::Cow::Owned(projected))
}

pub(super) fn escape_regexp_source(source: &JsString) -> JsString {
    if source.units().is_empty() {
        return "(?:)".into();
    }
    let mut escaped = Vec::new();
    let mut after_odd_backslashes = false;
    let mut in_character_class = false;
    for unit in source.units().iter() {
        match unit {
            REGEXP_DELIMITER if !after_odd_backslashes && !in_character_class => {
                escaped.extend([REGEXP_ESCAPE, REGEXP_DELIMITER]);
            }
            REGEXP_NEWLINE | REGEXP_CARRIAGE_RETURN => {
                if !after_odd_backslashes {
                    escaped.push(REGEXP_ESCAPE);
                }
                escaped.push(if unit == REGEXP_NEWLINE {
                    u16::from(b'n')
                } else {
                    u16::from(b'r')
                });
            }
            REGEXP_LINE_SEPARATOR | REGEXP_PARAGRAPH_SEPARATOR => {
                let escape = if unit == REGEXP_LINE_SEPARATOR {
                    [b'2' as u16, b'0' as u16, b'2' as u16, b'8' as u16]
                } else {
                    [b'2' as u16, b'0' as u16, b'2' as u16, b'9' as u16]
                };
                if !after_odd_backslashes {
                    escaped.push(REGEXP_ESCAPE);
                }
                escaped.push(u16::from(b'u'));
                escaped.extend(escape);
            }
            _ => escaped.push(unit),
        }
        if !after_odd_backslashes {
            if unit == u16::from(b'[') {
                in_character_class = true;
            } else if unit == u16::from(b']') {
                in_character_class = false;
            }
        }
        after_odd_backslashes = if unit == REGEXP_ESCAPE {
            !after_odd_backslashes
        } else {
            false
        };
    }
    JsString::from_units(&escaped)
}
