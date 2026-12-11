//! Teardown, pruning and the startup snapshot of crypto job state.
use super::*;
use crate::host::NodeHost;
use quench_runtime::Runtime;

type SharedRef = std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>;

impl crate::host::Teardown for State {
    fn teardown(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        #[cfg(quench_openssl_provider)]
        {
            let hashes =
                std::mem::take(&mut shared.borrow_mut().modules.crypto_secret_jobs.configured);
            for job in hashes {
                runtime.release_host_weak_root(job.identity);
            }
            shared.borrow_mut().modules.crypto_secret_jobs.digests = Default::default();
        }
        let entries = std::mem::take(&mut shared.borrow_mut().modules.crypto_secret_jobs.running);
        for entry in entries {
            runtime.release_host_weak_root(entry.identity);
        }
        let resources =
            std::mem::take(&mut shared.borrow_mut().modules.crypto_secret_jobs.resources);
        for resource in resources {
            runtime.release_host_weak_root(resource.identity);
            super::super::async_hooks_shared_vm::clear_context(runtime, &shared, resource.id);
        }
        // Dropping receivers causes late worker results to be dropped and cleansed.
    }

    fn prune(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        #[cfg(quench_openssl_provider)]
        {
            prune_configured(runtime, &shared);
        }
        prune_resources(runtime, &shared);
        prune_running(runtime, &shared);
    }
}

/// The indices, ascending, of the entries whose host identity no longer lives.
fn dead_indices(
    runtime: &Runtime<NodeHost>,
    identities: impl Iterator<Item = HostWeakRoot>,
) -> Vec<usize> {
    identities
        .enumerate()
        .filter_map(|(i, identity)| (!runtime.host_weak_root_is_live(identity)).then_some(i))
        .collect()
}
#[cfg(quench_openssl_provider)]
fn prune_configured(runtime: &mut Runtime<NodeHost>, shared: &SharedRef) {
    let dead = dead_indices(
        runtime,
        shared
            .borrow()
            .modules
            .crypto_secret_jobs
            .configured
            .iter()
            .map(|job| job.identity),
    );
    for index in dead.into_iter().rev() {
        let job = shared
            .borrow_mut()
            .modules
            .crypto_secret_jobs
            .configured
            .remove(index);
        runtime.release_host_weak_root(job.identity);
    }
}
fn prune_resources(runtime: &mut Runtime<NodeHost>, shared: &SharedRef) {
    let dead = dead_indices(
        runtime,
        shared
            .borrow()
            .modules
            .crypto_secret_jobs
            .resources
            .iter()
            .map(|resource| resource.identity),
    );
    for index in dead.into_iter().rev() {
        let resource = shared
            .borrow_mut()
            .modules
            .crypto_secret_jobs
            .resources
            .remove(index);
        runtime.release_host_weak_root(resource.identity);
        super::super::async_hooks_shared_vm::complete_runtime_context(runtime, resource.id);
    }
}
fn prune_running(runtime: &mut Runtime<NodeHost>, shared: &SharedRef) {
    let dead = dead_indices(
        runtime,
        shared
            .borrow()
            .modules
            .crypto_secret_jobs
            .running
            .iter()
            .map(|entry| entry.identity),
    );
    for index in dead.into_iter().rev() {
        let entry = shared
            .borrow_mut()
            .modules
            .crypto_secret_jobs
            .running
            .remove(index);
        runtime.release_host_weak_root(entry.identity);
    }
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        _: &mut quench_runtime::SnapshotWriter<'_>,
    ) -> Result<(), String> {
        use crate::host::startup_snapshot::require_quiescent;
        let Self {
            running,
            resources,
            #[cfg(quench_openssl_provider)]
            configured,
            #[cfg(quench_openssl_provider)]
            digests,
        } = self;
        require_quiescent(running.is_empty() && resources.is_empty(), "a crypto job")?;
        #[cfg(quench_openssl_provider)]
        require_quiescent(
            configured.is_empty() && digests.snapshot_quiescent(),
            "a crypto digest",
        )?;
        Ok(())
    }
    pub(crate) fn read_snapshot(
        &mut self,
        _: &mut quench_runtime::SnapshotReader<'_, '_>,
    ) -> Result<(), String> {
        Ok(())
    }
}
