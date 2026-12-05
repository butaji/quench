//! The syntax errors a JSON parse reports, as V8 names them.

use super::*;

/// A JSON syntax error and the unit it reports, an index into the parsed units.
#[derive(Debug)]
pub(super) struct JsonParseError {
    pub(super) syntax: JsonSyntax,
    pub(super) position: usize,
}

/// A JSON syntax error as V8's `JsonParser` reports it (`MessageTemplate::kJsonParse*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum JsonSyntax {
    /// The unit reported is not a token the grammar allows there; its message follows from
    /// the unit (`JsonParser::ReportUnexpectedCharacter`).
    Unexpected,
    UnterminatedString,
    ExpectedPropertyNameOrBrace,
    ExpectedCommaOrBracket,
    ExpectedCommaOrBrace,
    ExpectedDoubleQuotedPropertyName,
    ExpectedColon,
    ExponentMissingNumber,
    UnterminatedFraction,
    NonWhitespaceAfter,
    /// The unit after a backslash escapes nothing; past Latin-1 it is `Unexpected`.
    BadEscape,
    BadControlCharacter,
    BadUnicodeEscape,
    NoNumberAfterMinus,
}

/// The message of each syntax error V8 reports with its position, which follows the message.
/// `Unexpected` has none: its message follows from the unit (`json_syntax_message`).
const POSITIONED_MESSAGES: [(JsonSyntax, &str); 13] = [
    (
        JsonSyntax::UnterminatedString,
        "Unterminated string in JSON",
    ),
    (
        JsonSyntax::ExpectedPropertyNameOrBrace,
        "Expected property name or '}' in JSON",
    ),
    (
        JsonSyntax::ExpectedCommaOrBracket,
        "Expected ',' or ']' after array element in JSON",
    ),
    (
        JsonSyntax::ExpectedCommaOrBrace,
        "Expected ',' or '}' after property value in JSON",
    ),
    (
        JsonSyntax::ExpectedDoubleQuotedPropertyName,
        "Expected double-quoted property name in JSON",
    ),
    (
        JsonSyntax::ExpectedColon,
        "Expected ':' after property name in JSON",
    ),
    (
        JsonSyntax::ExponentMissingNumber,
        "Exponent part is missing a number in JSON",
    ),
    (
        JsonSyntax::UnterminatedFraction,
        "Unterminated fractional number in JSON",
    ),
    (
        JsonSyntax::NonWhitespaceAfter,
        "Unexpected non-whitespace character after JSON",
    ),
    (JsonSyntax::BadEscape, "Bad escaped character in JSON"),
    (
        JsonSyntax::BadControlCharacter,
        "Bad control character in string literal in JSON",
    ),
    (JsonSyntax::BadUnicodeEscape, "Bad Unicode escape in JSON"),
    (
        JsonSyntax::NoNumberAfterMinus,
        "No number after minus sign in JSON",
    ),
];

impl JsonSyntax {
    /// The message of an error V8 reports with its position, which follows the message.
    pub(super) fn positioned_message(self) -> &'static str {
        POSITIONED_MESSAGES
            .iter()
            .find(|(syntax, _)| *syntax == self)
            .map_or_else(
                || unreachable!("an unexpected unit's message follows from the unit"),
                |&(_, message)| message,
            )
    }
}

/// V8's message for JSON.rawJSON text that is not one whole primitive
/// (`MessageTemplate::kInvalidRawJsonValue`).
pub(super) const JSON_INVALID_RAW_TEXT: &str = "Invalid value for JSON.rawJSON";
