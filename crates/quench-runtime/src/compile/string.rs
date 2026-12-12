use oxc_ast::ast::{StringLiteral, TemplateElementValue};

use crate::bytecode::Constant;
use quench_regexp::UNICODE_ESCAPE_DIGITS;

const OCTAL_ESCAPE_DIGITS_FOR_ZERO_TO_THREE: usize = 3;
const OCTAL_ESCAPE_DIGITS_FOR_FOUR_TO_SEVEN: usize = 2;
/// The digits of a `\xHH` escape.
const HEX_BYTE_ESCAPE_DIGITS: usize = 2;
/// The value of the hexadecimal digits `a` and `A`, the first letter digit (ECMA-262 `HexDigit`).
const HEX_LETTER_DIGIT_BASE: u8 = 10;
/// The most UTF-16 code units one `char` encodes to.
const MAX_UNITS_PER_CHAR: usize = char::MAX.len_utf16();
/// The character escapes that denote one control unit, as `(escape, unit)`.
const SIMPLE_ESCAPE_UNITS: [(char, u16); 6] = [
    ('b', 8),
    ('f', 12),
    ('n', 10),
    ('r', 13),
    ('t', 9),
    ('v', 11),
];

pub(super) fn constant(value: &StringLiteral<'_>) -> Constant {
    // The parser's value is the literal's, escapes decoded, unless it holds a lone surrogate,
    // which the parser spells lossily: only that one decodes the raw text again, unit by unit
    // (babylonjs-startup's shader sources made this 2.4% of its instructions).
    if is_well_formed(value) {
        return Constant::String(value.value.as_str().into());
    }
    from_raw(
        value.raw.as_ref().map(|raw| raw.as_str()),
        value.value.as_str(),
        true,
    )
}

/// Whether `value` is well-formed Unicode, the `Constant::String` that `constant` makes: the
/// parser's own fact (`StringLiteral::lone_surrogates`), which a property key's test
/// (`FunctionCompiler::static_key`) reads on every quoted key without scanning its text.
pub(super) fn is_well_formed(value: &StringLiteral<'_>) -> bool {
    !value.lone_surrogates
}

pub(super) fn template_constant(value: &TemplateElementValue<'_>) -> Constant {
    from_raw(
        Some(value.raw.as_str()),
        value.cooked.as_ref().map_or("", |text| text.as_str()),
        false,
    )
}

fn from_raw(raw: Option<&str>, fallback: &str, quoted: bool) -> Constant {
    let Some(raw) = raw else {
        return Constant::String(fallback.into());
    };
    // Without an escape the value is the literal's text between its quotes, as
    // `decode_units` would spell it unit by unit.
    let body = if quoted {
        let mut chars = raw.chars();
        chars.next();
        let rest = chars.as_str();
        rest.strip_suffix(['\'', '"']).unwrap_or(rest)
    } else {
        raw
    };
    if !body.contains('\\') {
        return Constant::String(body.into());
    }
    let units = decode_units(raw, quoted);
    match String::from_utf16(&units) {
        Ok(value) => Constant::String(value.into()),
        Err(_) => Constant::StringUnits(units.into()),
    }
}

fn decode_units(raw: &str, quoted: bool) -> Vec<u16> {
    let mut chars = raw.chars();
    if quoted {
        chars.next();
    }
    let mut units = Vec::new();
    while let Some(ch) = chars.next() {
        if quoted && matches!(ch, '\'' | '"') && chars.as_str().is_empty() {
            break;
        }
        if ch != '\\' {
            push_char(&mut units, ch);
            continue;
        }
        let Some(escape) = chars.next() else {
            break;
        };
        push_escape(&mut units, &mut chars, escape);
    }
    units
}

/// Pushes the units of the escape `\escape` whose operands follow in `chars`.
fn push_escape(units: &mut Vec<u16>, chars: &mut std::str::Chars<'_>, escape: char) {
    match escape {
        'u' => push_unicode_escape(units, chars),
        'x' => units.push(read_hex(chars, HEX_BYTE_ESCAPE_DIGITS) as u16),
        '\n' | '\u{2028}' | '\u{2029}' => {}
        '\r' => {
            if chars.clone().next() == Some('\n') {
                chars.next();
            }
        }
        '0'..='7' => units.push(read_octal_escape(chars, escape)),
        other => match simple_escape_unit(other) {
            Some(unit) => units.push(unit),
            None => push_char(units, other),
        },
    }
}

/// The code unit a single-letter control escape (`\b`, `\n`, ...) stands for.
fn simple_escape_unit(escape: char) -> Option<u16> {
    SIMPLE_ESCAPE_UNITS
        .iter()
        .find(|(name, _)| *name == escape)
        .map(|&(_, unit)| unit)
}

/// Pushes the code point of a `\u` escape: four hex digits, or a braced code point.
fn push_unicode_escape(units: &mut Vec<u16>, chars: &mut std::str::Chars<'_>) {
    let value = if chars.clone().next() == Some('{') {
        chars.next();
        braced_code_point(chars)
    } else {
        read_hex(chars, UNICODE_ESCAPE_DIGITS)
    };
    if value <= crate::unicode::UTF16_MAX_CODE_UNIT {
        units.push(value as u16);
    } else if let Some(ch) = char::from_u32(value) {
        push_char(units, ch);
    }
}

/// The value of a braced code point's hex digits, through its closing brace.
fn braced_code_point(chars: &mut std::str::Chars<'_>) -> u32 {
    let mut value = 0_u32;
    for digit in chars.by_ref() {
        if digit == '}' {
            break;
        }
        value = value * crate::units::HEXADECIMAL_RADIX + hex(digit).unwrap_or(0) as u32;
    }
    value
}

fn read_octal_escape(chars: &mut std::str::Chars<'_>, first: char) -> u16 {
    let maximum_digits = if first <= '3' {
        OCTAL_ESCAPE_DIGITS_FOR_ZERO_TO_THREE
    } else {
        OCTAL_ESCAPE_DIGITS_FOR_FOUR_TO_SEVEN
    };
    let mut value = first as u16 - b'0' as u16;
    let mut digits = 1;
    while digits < maximum_digits
        && chars
            .clone()
            .next()
            .is_some_and(|next| ('0'..='7').contains(&next))
    {
        let Some(next) = chars.next() else {
            break;
        };
        value = value * crate::units::OCTAL_RADIX as u16 + (next as u16 - b'0' as u16);
        digits += 1;
    }
    value
}

fn push_char(units: &mut Vec<u16>, value: char) {
    let mut buffer = [0; MAX_UNITS_PER_CHAR];
    units.extend(value.encode_utf16(&mut buffer).iter().copied());
}

fn read_hex(chars: &mut std::str::Chars<'_>, count: usize) -> u32 {
    (0..count).fold(0, |value, _| {
        value * crate::units::HEXADECIMAL_RADIX + chars.next().and_then(hex).unwrap_or(0) as u32
    })
}

fn hex(value: char) -> Option<u8> {
    match value {
        '0'..='9' => Some(value as u8 - b'0'),
        'a'..='f' => Some(value as u8 - b'a' + HEX_LETTER_DIGIT_BASE),
        'A'..='F' => Some(value as u8 - b'A' + HEX_LETTER_DIGIT_BASE),
        _ => None,
    }
}
