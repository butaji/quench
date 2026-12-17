//! The completion queue that query threads fill and the event loop drains, and the snapshot
//! form of a VM's DNS state.

use super::answers::{Reply, Status};
use super::State;
use quench_runtime::RootId;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub(super) struct Completion {
    pub(super) request: u64,
    pub(super) outcome: Result<Reply, Status>,
}

pub(super) type Completions = Arc<Mutex<VecDeque<Completion>>>;

pub(super) fn push(completions: &Completions, completion: Completion) {
    completions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push_back(completion);
}

pub(super) struct Pending {
    /// The retained request object whose `oncomplete` receives the outcome.
    pub(super) request: RootId,
    /// The query's channel.
    pub(super) channel: u64,
}

crate::host::startup_snapshot::snap_fields!(State {
    pending,
    channels,
    completions,
} quiescent(pending.is_empty() && channels.is_empty() && completions.lock().is_ok_and(|completions| completions.is_empty()), "a DNS channel") cleared(pending, channels));

