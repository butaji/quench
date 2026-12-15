//! Teardown, pruning and the startup snapshot of crypto job state.
use super::*;
use crate::host::NodeHost;
use crate::modules::weak_entries::{self, identified_by_field};
use quench_runtime::Runtime;

identified_by_field!(Running, Resource);
#[cfg(quench_openssl_provider)]
identified_by_field!(Configured);

type SharedRef = std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>;

impl crate::host::Teardown for State {
    fn teardown(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        #[cfg(quench_openssl_provider)]
        {
            weak_entries::drain(
                &mut shared.borrow_mut().modules.crypto_secret_jobs.configured,
                runtime,
            );
            shared.borrow_mut().modules.crypto_secret_jobs.digests = Default::default();
        }
        weak_entries::drain(&mut shared.borrow_mut().modules.crypto_secret_jobs.running, runtime);
        let mut resources =
            std::mem::take(&mut shared.borrow_mut().modules.crypto_secret_jobs.resources);
        weak_entries::drain_with(&mut resources, runtime, |runtime, resource| {
            super::super::async_hooks_shared_vm::clear_context(runtime, &shared, resource.id);
        });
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

#[cfg(quench_openssl_provider)]
fn prune_configured(runtime: &mut Runtime<NodeHost>, shared: &SharedRef) {
    weak_entries::prune(&mut shared.borrow_mut().modules.crypto_secret_jobs.configured, runtime);
}
fn prune_resources(runtime: &mut Runtime<NodeHost>, shared: &SharedRef) {
    let dead = weak_entries::take_dead(
        &mut shared.borrow_mut().modules.crypto_secret_jobs.resources,
        &*runtime,
    );
    weak_entries::retire(dead, runtime, |runtime, resource| {
        super::super::async_hooks_shared_vm::complete_runtime_context(runtime, resource.id);
    });
}
fn prune_running(runtime: &mut Runtime<NodeHost>, shared: &SharedRef) {
    weak_entries::prune(&mut shared.borrow_mut().modules.crypto_secret_jobs.running, runtime);
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        _: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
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
        _: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        Ok(())
    }
}
