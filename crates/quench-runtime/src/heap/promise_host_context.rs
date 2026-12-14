//! The host context a promise or reaction keeps in one word.

use crate::HostExecutionContext;

/// An `Option<HostExecutionContext>` a promise record keeps in one word, where the option's
/// tag would take a second: hosts number their contexts below `NO_HOST_CONTEXT`
/// (`Host::create_promise_context`, `Host::capture_job_context`), which stands for none. A
/// promise and each of its reactions keep one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredHostContext(u64);

/// The `StoredHostContext` of no context; hosts never number one so.
const NO_HOST_CONTEXT: u64 = u64::MAX;

impl StoredHostContext {
    /// The context of none.
    pub(crate) const NONE: Self = Self(NO_HOST_CONTEXT);
}

impl StoredHostContext {
    pub(crate) fn get(self) -> Option<HostExecutionContext> {
        (self.0 != NO_HOST_CONTEXT).then_some(HostExecutionContext(self.0))
    }

    /// The word the context is stored as, for a snapshot.
    pub(crate) fn raw(self) -> u64 {
        self.0
    }

    /// The context a stored word names (`raw`).
    pub(crate) fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

impl From<Option<HostExecutionContext>> for StoredHostContext {
    fn from(context: Option<HostExecutionContext>) -> Self {
        match context {
            Some(HostExecutionContext(number)) => {
                assert_ne!(
                    number, NO_HOST_CONTEXT,
                    "host contexts are numbered below NO_HOST_CONTEXT"
                );
                Self(number)
            }
            None => Self(NO_HOST_CONTEXT),
        }
    }
}
