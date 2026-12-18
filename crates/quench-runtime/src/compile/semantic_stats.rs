//! Capacity hints for OXC's semantic analysis, taken from the source length.
//!
//! The builder sizes its node, scope, symbol and reference tables from a count of the tree,
//! a whole walk before the analysis itself; the hints are the sizes a program of that many
//! bytes has: a little under a source of mostly code (minified text has 0.21 to 0.37 nodes
//! a byte), and the tables grow past them.

use super::{Diagnostic, DiagnosticKind, SYNTAX_ERROR_PREFIX, Span};
use oxc_ast::ast::Program;
use oxc_semantic::{SemanticBuilder, Stats};

/// Source bytes to one AST node.
const BYTES_PER_NODE: u32 = 4;
/// Source bytes to one lexical scope.
const BYTES_PER_SCOPE: u32 = 128;
/// Source bytes to one symbol.
const BYTES_PER_SYMBOL: u32 = 100;
/// Source bytes to one identifier reference.
const BYTES_PER_REFERENCE: u32 = 20;

/// A semantic analysis of `program` sized from its source length.
pub(super) fn builder<'a>(program: &Program<'_>) -> SemanticBuilder<'a> {
    let bytes = program.span.end.saturating_sub(program.span.start);
    SemanticBuilder::new().with_stats(Stats::new(
        bytes / BYTES_PER_NODE,
        bytes / BYTES_PER_SCOPE,
        bytes / BYTES_PER_SYMBOL,
        bytes / BYTES_PER_REFERENCE,
    ))
}

/// OXC's semantic analysis of `program`, its early errors as diagnostics of `name`. With
/// `checked_at_load`, the load's check of the same body (`BodyFacts::check`) already found its
/// early errors, so the analysis builds its facts without checking them a second time.
pub(super) fn checked_semantic<'a>(
    program: &'a Program<'a>,
    name: &str,
    checked_at_load: bool,
) -> Result<oxc_semantic::SemanticBuilderReturn<'a>, Vec<Diagnostic>> {
    let semantic = builder(program)
        .with_check_syntax_error(!checked_at_load)
        .build(program);
    if semantic.diagnostics.is_empty() {
        return Ok(semantic);
    }
    let syntax = |error| Diagnostic {
        kind: DiagnosticKind::Syntax,
        source: name.into(),
        message: format!("{SYNTAX_ERROR_PREFIX}{error}"),
        span: Span::default(),
    };
    Err(semantic.diagnostics.into_iter().map(syntax).collect())
}

#[cfg(test)]
#[path = "semantic_stats/tests.rs"]
mod tests;
