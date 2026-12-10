//! A replayed function's result, and the entries it wrote beyond the program's tables.
use super::*;

/// A function of a finished program, compiled again, and the table entries it wrote.
#[cfg_attr(not(feature = "verify-replay"), allow(dead_code))]
pub(crate) struct Recompiled {
    pub(crate) function: crate::bytecode::Function,
    /// Each entry the replay wrote, rendered, beside the program's entry at its index.
    pub(crate) entries: Vec<(&'static str, usize, String, String)>,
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

#[cfg(feature = "verify-replay")]
pub(super) fn replay_entries(
    compiler: &super::super::Compiler<'_>,
    program: &crate::bytecode::ResidualProgram,
) -> Vec<(&'static str, usize, String, String)> {
    let mut entries = Vec::new();
    fn written<T: Clone + std::fmt::Debug>(
        entries: &mut Vec<(&'static str, usize, String, String)>,
        table: &'static str,
        replayed: &SiteTable<'_, T>,
    ) {
        for (index, value) in replayed.written() {
            let loaded = replayed
                .as_slice()
                .get(index)
                .map_or_else(|| "<none>".to_owned(), |loaded| format!("{loaded:?}"));
            entries.push((table, index, format!("{value:?}"), loaded));
        }
    }
    written(&mut entries, "constants", &compiler.constants);
    method_site_entries(compiler, program, &mut entries);
    written(&mut entries, "field_sites", &compiler.sites.field_sites);
    written(&mut entries, "object_sites", &compiler.sites.object_sites);
    written(
        &mut entries,
        "regexp_literal_sites",
        &compiler.sites.regexp_literal_sites,
    );
    written(
        &mut entries,
        "literal_templates",
        &compiler.sites.literal_templates,
    );
    written(
        &mut entries,
        "superinstructions",
        &compiler.sites.superinstructions,
    );
    entries
}

#[cfg(not(feature = "verify-replay"))]
#[inline]
pub(super) fn replay_entries(
    _compiler: &super::super::Compiler<'_>,
    _program: &crate::bytecode::ResidualProgram,
) -> Vec<(&'static str, usize, String, String)> {
    Vec::new()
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
