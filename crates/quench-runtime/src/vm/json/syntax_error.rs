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

impl JsonSyntax {
    /// The message of an error V8 reports with its position, which follows the message.
    pub(super) fn positioned_message(self) -> &'static str {
        match self {
            Self::Unexpected => unreachable!("an unexpected unit's message follows from the unit"),
            Self::UnterminatedString => "Unterminated string in JSON",
            Self::ExpectedPropertyNameOrBrace => "Expected property name or '}' in JSON",
            Self::ExpectedCommaOrBracket => "Expected ',' or ']' after array element in JSON",
            Self::ExpectedCommaOrBrace => "Expected ',' or '}' after property value in JSON",
            Self::ExpectedDoubleQuotedPropertyName => {
                "Expected double-quoted property name in JSON"
            }
            Self::ExpectedColon => "Expected ':' after property name in JSON",
            Self::ExponentMissingNumber => "Exponent part is missing a number in JSON",
            Self::UnterminatedFraction => "Unterminated fractional number in JSON",
            Self::NonWhitespaceAfter => "Unexpected non-whitespace character after JSON",
            Self::BadEscape => "Bad escaped character in JSON",
            Self::BadControlCharacter => "Bad control character in string literal in JSON",
            Self::BadUnicodeEscape => "Bad Unicode escape in JSON",
            Self::NoNumberAfterMinus => "No number after minus sign in JSON",
        }
    }
}

/// V8's message for JSON.rawJSON text that is not one whole primitive
/// (`MessageTemplate::kInvalidRawJsonValue`).
pub(super) const JSON_INVALID_RAW_TEXT: &str = "Invalid value for JSON.rawJSON";
