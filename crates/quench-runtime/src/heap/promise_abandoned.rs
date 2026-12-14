//! The host contexts of promises a sweep frees, for the host to release.

use super::promise_record::{PromiseRareTable, PromiseRecord};
use crate::HostExecutionContext;

/// The host contexts of promises the sweep freed, for the host to release: the job tokens of
/// reactions that never ran (`Host::release_job_context`) and the promises' own contexts
/// (`Host::release_promise_contexts`). The host allocates the two kinds independently, so
/// their numbers can coincide and each kind keeps its own list.
#[derive(Debug, Default)]
pub struct AbandonedHostContexts {
    pub(crate) jobs: Vec<HostExecutionContext>,
    pub(crate) promises: Vec<HostExecutionContext>,
}

impl AbandonedHostContexts {
    /// The contexts a dead promise's record held, read from its rare part in `table`.
    pub(crate) fn abandon(&mut self, record: &PromiseRecord, table: &PromiseRareTable) {
        // Plain loops: most dead promises are settled, with no reactions, under a host that
        // gave them no context, and an adapter chain costs each of them its setup.
        for reaction in record.reactions(table) {
            if let Some(context) = reaction.execution_context.get() {
                self.jobs.push(context);
            }
        }
        if let Some(context) = record.host_context(table).get() {
            self.promises.push(context);
        }
    }

    pub(crate) fn append(&mut self, other: Self) {
        self.jobs.extend(other.jobs);
        self.promises.extend(other.promises);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.jobs.is_empty() && self.promises.is_empty()
    }
}
