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

/// What the entry's input is. The eval facts a host reads derive from it; a file entry is the default.
#[derive(Clone, Copy, Default)]
pub(crate) enum InputKind {
    #[default]
    File,
    Stdin,
    /// Eval source, with whether it is nonempty and whether it binds `crypto`.
    Eval {
        nonempty: bool,
        crypto: bool,
    },
}

impl InputKind {
    /// The inline source a file or eval entry is named by: `[eval]` for everything but stdin.
    pub(crate) fn inline_source(self) -> InlineSource {
        match self {
            Self::Stdin => InlineSource::Stdin,
            Self::File | Self::Eval { .. } => InlineSource::Eval,
        }
    }

    pub(crate) fn is_eval(self) -> bool {
        matches!(self, Self::Eval { .. })
    }

    /// Node's default argument slice uses the normalized, nonempty eval source.
    pub(crate) fn eval_source_nonempty(self) -> bool {
        matches!(self, Self::Eval { nonempty: true, .. })
    }

    /// Whether CommonJS eval source binds `crypto` to `node:crypto` (`names_crypto`).
    pub(crate) fn binds_crypto(self) -> bool {
        matches!(self, Self::Eval { crypto: true, .. })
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
