//! What the bodies released inside a checked body reach outside it.
use super::*;

/// What the bodies released inside a checked body reach outside themselves
/// (`BodyFacts::compose_released`).
pub(super) struct Released {
    /// Every released body's free names bound what it reaches by name.
    pub(super) bounded: bool,
    /// Every free name of a released body.
    pub(super) reached: FxHashSet<Box<str>>,
    /// Those the checked body does not bind where the released body lies: its own free names.
    pub(super) free: Vec<Box<str>>,
}

/// The functions of a checked body whose bodies were released and checked inside it, by
/// start, with their scopes.
pub(super) struct ReleasedInside<'f> {
    pub(super) facts: &'f BodyFacts,
    pub(super) inside: Vec<(u32, Option<oxc_syntax::scope::ScopeId>)>,
}

impl<'a> crate::compile::ast_visit::AstVisitor<'a> for ReleasedInside<'_> {
    fn interests(&self) -> crate::compile::ast_visit::AstInterests {
        crate::compile::ast_visit::AstInterests::visit(&[
            crate::compile::ast_visit::AstKind::Function,
        ])
    }

    fn visit_function(
        &mut self,
        function: &oxc_ast::ast::Function<'a>,
        _: oxc_syntax::scope::ScopeFlags,
    ) -> crate::compile::ast_visit::WalkControl {
        let start = function.span.start;
        let released = function
            .body
            .as_ref()
            .is_some_and(|body| body.statements.is_empty())
            && (self.facts.free_names.contains_key(&start) || self.facts.unbounded.contains(start));
        if released {
            self.inside.push((start, function.scope_id.get()));
            crate::compile::ast_visit::WalkControl::Skip
        } else {
            crate::compile::ast_visit::WalkControl::Continue
        }
    }
}
