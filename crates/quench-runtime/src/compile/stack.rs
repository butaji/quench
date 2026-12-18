//! Bound AST traversal before recursive semantic and lowering passes. The walk itself lives in
//! `checks`, shared with the other read-only passes.
use oxc_ast::ast::Program;

use super::checks::{Passes, walk};

pub(crate) fn validate_parsed(
    parsed: &oxc_parser::ParserReturn<'_>,
) -> Result<(), crate::stack::StackExhausted> {
    if parsed.stack_exhausted {
        return Err(crate::stack::StackExhausted);
    }
    validate(&parsed.program)
}

pub(super) fn validate(program: &Program<'_>) -> Result<(), crate::stack::StackExhausted> {
    if walk(
        program,
        Passes {
            depth: true,
            ..Passes::default()
        },
    )
    .stack_exhausted
    {
        Err(crate::stack::StackExhausted)
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "stack/tests.rs"]
mod tests;
