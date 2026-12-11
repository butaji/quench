use super::*;

/// A builtin specifier: recorded as a load's builtin only.
pub(super) fn record_builtin(graph: &mut DependencyGraph, specifier: String, kind: RequestKind) {
    if matches!(kind, RequestKind::Load) {
        graph.builtins.insert(specifier);
    }
}
