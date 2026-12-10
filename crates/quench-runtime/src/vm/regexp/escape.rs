//! RegExp.escape: encodes a string so it can be embedded in a pattern as literal text.
use super::*;
use crate::unicode::{SUPPLEMENTARY_CODE_POINT_START, SURROGATE_PAYLOAD_SHIFT};

/// The code units of a surrogate pair.
const ESCAPE_PAIR_UNITS: usize = 2;

pub(super) fn escape_regexp_string(input: &JsString) -> JsString {
    let units = input.units();
    let mut escaped = String::new();
    let mut index = 0;
    while let Some(unit) = units.get(index) {
        if (HIGH_SURROGATE_START..=HIGH_SURROGATE_END).contains(&unit)
            && units
                .get(index + 1)
                .is_some_and(|next| (LOW_SURROGATE_START..=LOW_SURROGATE_END).contains(&next))
        {
            let scalar = SUPPLEMENTARY_CODE_POINT_START
                + ((u32::from(unit) - u32::from(HIGH_SURROGATE_START)) << SURROGATE_PAYLOAD_SHIFT)
                + u32::from(units.at(index + 1))
                - u32::from(LOW_SURROGATE_START);
            if let Some(character) = char::from_u32(scalar) {
                escape_regexp_character(&mut escaped, character, index == 0);
            }
            index += ESCAPE_PAIR_UNITS;
        } else if (HIGH_SURROGATE_START..=LOW_SURROGATE_END).contains(&unit) {
            escaped.push_str(&format!("\\u{unit:04x}"));
            index += 1;
        } else {
            if let Some(character) = char::from_u32(u32::from(unit)) {
                escape_regexp_character(&mut escaped, character, index == 0);
            }
            index += 1;
        }
    }
    JsString::from(escaped)
}

fn escape_regexp_character(output: &mut String, character: char, first: bool) {
    if first && character.is_ascii_alphanumeric() {
        push_hex_escape(output, character);
    } else if let Some(escape) = regexp_escape_control(character) {
        output.push_str(escape);
    } else if "^$\\.*+?()[]{}|/".contains(character) {
        output.push('\\');
        output.push(character);
    } else if is_hex_escaped_punctuation(character) {
        push_hex_escape(output, character);
    } else if character.is_control() || character.is_whitespace() || character == '\u{FEFF}' {
        push_code_unit_escape(output, character);
    } else {
        output.push(character);
    }
}

fn is_hex_escaped_punctuation(character: char) -> bool {
    ",-=<>#&!%:;@~'`\"".contains(character) || character == ' '
}

fn push_hex_escape(output: &mut String, character: char) {
    output.push_str(&format!("\\x{:02x}", u32::from(character)));
}

/// A control or space character: two hex digits when it fits a byte, else four.
fn push_code_unit_escape(output: &mut String, character: char) {
    if u32::from(character) <= u32::from(u8::MAX) {
        push_hex_escape(output, character);
    } else {
        output.push_str(&format!("\\u{:04x}", u32::from(character)));
    }
}

fn regexp_escape_control(character: char) -> Option<&'static str> {
    match character {
        '\n' => Some("\\n"),
        '\r' => Some("\\r"),
        '\t' => Some("\\t"),
        '\u{000B}' => Some("\\v"),
        '\u{000C}' => Some("\\f"),
        _ => None,
    }
}
