//! The early verification of the checked bodies (`QUENCH_DEV=early-verify`).
use super::*;

impl BodyFacts {
    /// The `stat` trace of a body the parse checked: whether its parse is sure, and what its
    /// compile-time facts say.
    pub(super) fn trace_early_stat(&self, program: &Program<'_>, sure: bool) {
        if verify_early() && crate::trace::Dev::EarlyVerify.value() == Some("stat") {
            eprintln!(
                "early-stat: {} {} {} deferred={} at_load={}",
                if sure { "sure" } else { "unsure" },
                program.span.start,
                program.span.end - program.span.start,
                self.call_only_deferred,
                crate::compile::call_only::compiles_at_load(program, false, false)
            );
        }
    }

    /// Under `verify_early`, reports where the free names the parse tracked differ from the
    /// semantic ones.
    pub(super) fn verify_free_names(
        &self,
        program: &Program<'_>,
        early: &[&str],
        scoping: &oxc_semantic::Scoping,
        inner: &Released,
    ) {
        let semantic = inner
            .bounded
            .then(|| {
                crate::compile::first_call::free_names(program, scoping, &inner.free, &|start| {
                    self.bounds_names(start)
                })
            })
            .flatten();
        let tracked = parse_free_names(program, early, &|start| self.bounds_names(start));
        if semantic.as_ref().map(|names| &names.1) != tracked.as_ref().map(|names| &names.1) {
            eprintln!(
                "early-verify: free names differ at {}: semantic {:?} parse {:?}",
                program.span.start,
                semantic.map(|names| names.1),
                tracked.map(|names| names.1)
            );
        }
    }
}

/// Whether each checked body is checked both ways and the parse's verdict compared with the
/// semantic analysis' (`QUENCH_DEV=early-verify`), instead of taking the parse's where it is sure.
pub(super) fn verify_early() -> bool {
    static VERIFY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *VERIFY.get_or_init(|| crate::trace::Dev::EarlyVerify.on())
}
