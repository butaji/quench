//! Errors raised while compiling a chunk: a syntax error from the front end, or a scope or
//! program error found while lowering the parsed chunk.

use quench_lua_syntax::LuaError;
use quench_lua_syntax::ast::Span;
use std::fmt;

/// A compile error. It names the source position it points at, when it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileError {
    pub kind: CompileErrorKind,
    pub span: Option<Span>,
}

impl CompileError {
    /// An error at `span` of the source.
    pub fn at(span: Span, kind: CompileErrorKind) -> Self {
        Self {
            kind,
            span: Some(span),
        }
    }

    /// An error that names no source position.
    pub fn unlocated(kind: CompileErrorKind) -> Self {
        Self { kind, span: None }
    }
}

impl From<LuaError> for CompileError {
    fn from(err: LuaError) -> Self {
        Self::at(err.span, CompileErrorKind::Syntax(err.kind))
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.span {
            Some(span) => write!(f, "{}:{}: {}", span.line, span.col, self.kind),
            None => write!(f, "{}", self.kind),
        }
    }
}

/// What went wrong in a chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileErrorKind {
    /// A syntax error the front end found.
    Syntax(quench_lua_syntax::LuaErrorKind),
    ConstAssign(String),
    DuplicateLabel(String),
    NoVisibleLabel(String),
    GotoIntoLocalScope(String),
    BreakOutsideLoop,
    /// A program the runtime rejected when it validated the compiled functions.
    InvalidProgram(String),
}

impl fmt::Display for CompileErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(kind) => write!(f, "{kind}"),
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
