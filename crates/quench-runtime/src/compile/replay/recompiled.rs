//! A replayed function's result, and the entries it wrote beyond the program's tables.
use super::*;

/// A function of a finished program, compiled again.
#[allow(dead_code)]
pub(crate) struct Recompiled {
    pub(crate) function: crate::bytecode::Function,
}

/// Compiles function `id` of `program` again from its source, as the load compiled it.
/// Without the source routes (`source_routes`) a function never compiles again.
#[inline]
pub(crate) fn recompile(
    program: &crate::bytecode::ResidualProgram,
    id: u32,
) -> Result<Recompiled, String> {
    super::super::source_routes::routes().map_or_else(
        || Err("source compilation is unavailable".to_owned()),
        |routes| (routes.recompile)(program, id),
    )
}

impl ShiftSpans {
    pub(in crate::compile) fn shift(&self, span: &mut oxc_span::Span) {
        oxc_ast_visit::VisitMut::visit_span(&mut Self(self.0), span);
    }
}

impl Default for super::super::NameSharedSites<'_> {
    /// A load's, which has given out none yet.
    fn default() -> Self {
        Self::Load {
            sites: FxHashMap::default(),
            next: crate::bytecode::UNIQUE_CACHE_SITES,
        }
    }
}
