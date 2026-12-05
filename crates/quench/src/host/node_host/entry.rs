//! How a host's program enters: the eval or stdin source it runs, and the CommonJS entry file.

use crate::shared_run::EntryGoal;

#[derive(Clone, Copy, Default)]
pub(crate) enum InlineSource {
    #[default]
    Eval,
    Stdin,
}
impl InlineSource {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Eval => "[eval]",
            Self::Stdin => "[stdin]",
        }
    }
    pub(crate) fn compilation_name(self) -> &'static str {
        match self {
            Self::Eval => "<eval>",
            Self::Stdin => "[stdin]",
        }
    }
}

#[derive(Clone)]
pub(crate) struct CommonJsEntry {
    pub(crate) path: std::path::PathBuf,
    pub(crate) goal: EntryGoal,
}

/// Before node:module is built the loader owns its cache directly. Thereafter
/// Module._cache is authoritative, including guest replacement of that property.
#[derive(Clone, Copy)]
pub(crate) enum CommonJsCache {
    Bootstrap(quench_runtime::RootId),
    Module(quench_runtime::RootId),
}
