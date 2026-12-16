use super::*;

/// Whether the function `program` holds may reach its scopes by name (direct `eval`, `with`),
/// which its free names do not bound: its tree holds a `with` statement or a reference named
/// `eval`, or a body released from it (statements empty) whose text names either and that
/// `bounded` does not know to bound its names (checked alone, `BodyFacts::check`). A text
/// naming neither needs no walk. The words in comments, strings and longer names (`startsWith`,
/// `evaluate`) do not count: a bundle's module that holds them stays a stub.
pub(in crate::compile) fn reaches_scopes_by_name(
    program: &Program<'_>,
    bounded: &dyn Fn(u32) -> bool,
) -> bool {
    let Some(text) = program
        .source_text
        .get(program.span.start as usize..program.span.end as usize)
    else {
        return true;
    };
    if !names_scope_words(text) {
        return false;
    }
    let mut reach = ReachByName {
        source: program.source_text,
        bounded,
    };
    crate::compile::ast_visit::visit_program(&mut reach, program)
}

/// Whether `text` holds either word a reach by name needs.
fn names_scope_words(text: &str) -> bool {
    text.contains("eval") || text.contains("with")
}

/// Finds a reach by name in a tree (`reaches_scopes_by_name`).
struct ReachByName<'s, 'b> {
    source: &'s str,
    bounded: &'b dyn Fn(u32) -> bool,
}

impl ReachByName<'_, '_> {
    /// Whether a body whose statements are empty, at `body` of the function at `start`, was
    /// released with text that may reach by name, and is not known to bound its names.
    fn released_reaches(&self, start: u32, body: oxc_span::Span) -> bool {
        let text = self
            .source
            .get(body.start as usize..body.end as usize)
            .unwrap_or("eval");
        names_scope_words(text) && !(self.bounded)(start)
    }
}

impl<'a> crate::compile::ast_visit::AstVisitor<'a> for ReachByName<'_, '_> {
    fn interests(&self) -> crate::compile::ast_visit::AstInterests {
        use crate::compile::ast_visit::{AstInterests, AstKind, AstMask};
        AstInterests::visit(&[
            AstKind::IdentifierReference,
            AstKind::Function,
            AstKind::ArrowFunctionExpression,
        ])
        .with_stop(AstMask::of(&[AstKind::WithStatement]))
    }

    fn visit_identifier_reference(
        &mut self,
        reference: &oxc_ast::ast::IdentifierReference<'a>,
    ) -> crate::compile::ast_visit::WalkControl {
        crate::compile::ast_visit::WalkControl::stop_if(reference.name.as_str() == "eval")
    }

    fn visit_function(
        &mut self,
        function: &oxc_ast::ast::Function<'a>,
        _: oxc_syntax::scope::ScopeFlags,
    ) -> crate::compile::ast_visit::WalkControl {
        use crate::compile::ast_visit::{WalkControl, visit_formal_parameters};
        match function.body.as_deref() {
            Some(body) if body.statements.is_empty() => {
                if self.released_reaches(function.span.start, body.span)
                    || visit_formal_parameters(self, &function.params)
                {
                    WalkControl::Stop
                } else {
                    WalkControl::Skip
                }
            }
            _ => WalkControl::Continue,
        }
    }

    fn visit_arrow_function_expression(
        &mut self,
        arrow: &oxc_ast::ast::ArrowFunctionExpression<'a>,
    ) -> crate::compile::ast_visit::WalkControl {
        use crate::compile::ast_visit::{WalkControl, visit_formal_parameters};
        if let oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) = &arrow.body
            && body.statements.is_empty()
        {
            if self.released_reaches(arrow.span.start, body.span)
                || visit_formal_parameters(self, &arrow.params)
            {
                WalkControl::Stop
            } else {
                WalkControl::Skip
            }
        } else {
            WalkControl::Continue
        }
    }
}
