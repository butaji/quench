//! `NodeHost`'s fields in a startup snapshot (`crate::host::startup_snapshot`): each is
//! written, left to the restoring process, or required empty at the snapshot point.

mod adopt;
mod shared;
#[cfg(test)]
mod tests;

use super::*;
use crate::host::startup_snapshot::{HostSnap, require_quiescent};
use quench_runtime::{SnapshotReader, SnapshotWriter};

impl NodeHost {
    /// The host's part of a snapshot: of a startup snapshot, which the restoring host finishes
    /// installing (`Host::resume`), or `at_rest`, of a run saved at its wait for input
    /// (`aot::prefix::reach_wait`), whose installation is finished and whose run has begun.
    /// Left to the restoring process or required empty: the installation, the process's own entry
    /// and environment, the image's linked operations and polled sources, the builtins a snapshot
    /// under construction loads, and this process's filesystem caches. `bootstrapped` is set again
    /// from `at_rest`.
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut SnapshotWriter<'_>,
        at_rest: bool,
    ) -> Result<(), String> {
        require_quiescent(
            self.net_pending_writes.is_empty()
                && self.net_pending_ends.is_empty()
                && self.net_pending_destroys.is_empty(),
            "socket writes",
        )?;
        writer.u64(crate::host::shared_vm::BOOTSTRAP_ABI);
        writer.u8(u8::from(at_rest));
        self.shared_state.borrow().write_snapshot(writer)
    }

    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut SnapshotReader<'_, '_>,
    ) -> Result<(), String> {
        if reader.u64()? != crate::host::shared_vm::BOOTSTRAP_ABI {
            return Err("Node bootstrap ABI does not match runtime".into());
        }
        self.bootstrapped = reader.u8()? != 0;
        self.shared_state.borrow_mut().read_snapshot(reader)
    }
}

impl HostSnap for CommonJsCache {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        let (tag, root) = match *self {
            Self::Bootstrap(root) => (false, root),
            Self::Module(root) => (true, root),
        };
        writer.bool(tag);
        writer.root(root)
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        Ok(if reader.bool()? {
            Self::Module(reader.root()?)
        } else {
            Self::Bootstrap(reader.root()?)
        })
    }
}
