//! The completion queue that query threads fill and the event loop drains, and the snapshot
//! form of a VM's DNS state.

use super::State;
use super::answers::{Reply, Status};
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

impl State {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::SnapshotWriter<'_>,
    ) -> Result<(), String> {
        use crate::host::startup_snapshot::{HostSnap, require_quiescent};
        let Self {
            next_id,
            pending,
            channels,
            completions,
        } = self;
        require_quiescent(
            pending.is_empty()
                && channels.is_empty()
                && completions
                    .lock()
                    .is_ok_and(|completions| completions.is_empty()),
            "a DNS channel",
        )?;
        next_id.write(writer)
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::SnapshotReader<'_, '_>,
    ) -> Result<(), String> {
        self.next_id = crate::host::startup_snapshot::HostSnap::read(reader)?;
        Ok(())
    }
}
