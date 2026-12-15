//! Errors raised while lexing, parsing or compiling a Lua chunk.

use crate::ast::Span;
use crate::lexer::{Keyword, Punct};
use std::fmt;

/// A lexing, parsing or compiling error. It names the source position it points at, when it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaError {
    pub kind: LuaErrorKind,
    pub span: Option<Span>,
}

impl LuaError {
    /// An error at `span` of the source.
    pub fn at(span: Span, kind: LuaErrorKind) -> Self {
        Self {
            kind,
            span: Some(span),
        }
    }

    /// An error that names no source position.
    pub fn unlocated(kind: LuaErrorKind) -> Self {
        Self { kind, span: None }
    }
}

impl fmt::Display for LuaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.span {
            Some(span) => write!(f, "{}:{}: {}", span.line, span.col, self.kind),
            None => write!(f, "{}", self.kind),
        }
    }
}

/// What went wrong in a chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaErrorKind {
    UnexpectedSymbol(u8),
    MalformedNumber,
    UnfinishedString,
    UnfinishedLongString,
    UnfinishedEscape,
    InvalidEscape(u8),
    InvalidHexEscape,
    DecimalEscapeTooLarge,
    MissingUnicodeBrace,
    UnicodeTooLarge,
    InvalidUnicodeEscape,
    ExpectedKeyword(Keyword),
    ExpectedPunct(Punct),
    ExpectedIdentifier,
    UnexpectedAfterChunk,
    UnexpectedKeyword,
    UnknownAttribute(String),
    UnexpectedExpression,
    InvalidAssignTarget,
    ExpectedFunctionArgs,
    ConstAssign(String),
    DuplicateLabel(String),
    NoVisibleLabel(String),
    GotoIntoLocalScope(String),
    BreakOutsideLoop,
    /// A program the runtime rejected when it validated the compiled functions.
    InvalidProgram(String),
}

impl fmt::Display for LuaErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedSymbol(b) => write!(f, "unexpected symbol '{}'", char::from(*b)),
            Self::MalformedNumber => f.write_str("malformed number"),
            Self::UnfinishedString => f.write_str("unfinished string"),
            Self::UnfinishedLongString => f.write_str("unfinished long string/comment"),
            Self::UnfinishedEscape => f.write_str("unfinished escape"),
            Self::InvalidEscape(b) => write!(f, "invalid escape '\\{}'", char::from(*b)),
            Self::InvalidHexEscape => f.write_str("invalid \\x escape"),
            Self::DecimalEscapeTooLarge => f.write_str("decimal escape too large"),
            Self::MissingUnicodeBrace => f.write_str("missing '{' in \\u"),
            Self::UnicodeTooLarge => f.write_str("UTF-8 value too large"),
            Self::InvalidUnicodeEscape => f.write_str("invalid \\u escape"),
            Self::ExpectedKeyword(kw) => write!(f, "expected '{}'", kw.text()),
            Self::ExpectedPunct(p) => write!(f, "expected '{}'", p.text()),
            Self::ExpectedIdentifier => f.write_str("expected identifier"),
            Self::UnexpectedAfterChunk => f.write_str("unexpected token near end of chunk"),
            Self::UnexpectedKeyword => f.write_str("unexpected keyword in statement"),
            Self::UnknownAttribute(attr) => write!(f, "unknown attribute '{attr}'"),
            Self::UnexpectedExpression => f.write_str("syntax error: unexpected expression"),
            Self::InvalidAssignTarget => f.write_str("syntax error: invalid assignment target"),
            Self::ExpectedFunctionArgs => f.write_str("expected function arguments"),
            Self::ConstAssign(name) => {
                write!(f, "attempt to assign to const variable '{name}'")
            }
            Self::DuplicateLabel(name) => write!(f, "label '{name}' already defined"),
            Self::NoVisibleLabel(name) => write!(f, "no visible label '{name}'"),
            Self::GotoIntoLocalScope(name) => {
                write!(f, "<goto {name}> jumps into scope of local")
            }
            Self::BreakOutsideLoop => f.write_str("break outside loop"),
            Self::InvalidProgram(message) => f.write_str(message),
        }
    }
}
