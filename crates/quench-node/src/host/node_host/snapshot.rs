//! `NodeHost`'s fields in a startup snapshot (`crate::host::startup_snapshot`): each is
//! written, left to the restoring process, or required empty at the snapshot point.

mod shared;
#[cfg(test)]
mod tests;

use super::*;
use crate::host::startup_snapshot::require_quiescent;

impl NodeHost {
    /// The host's part of a snapshot: of a startup snapshot, which the restoring host finishes
    /// installing (`Host::resume`), or `at_rest`, of a run saved at rest, whose installation is
    /// finished and whose run has begun.
    /// Left to the restoring process or required empty: the installation, the process's own entry
    /// and environment, the image's linked operations and polled sources, the builtins a snapshot
    /// under construction loads, and this process's filesystem caches. `bootstrapped` is set again
    /// from `at_rest`.
    pub fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
        at_rest: bool,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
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

    pub fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        if reader.u64()? != crate::host::shared_vm::BOOTSTRAP_ABI {
            return Err("Node bootstrap ABI does not match runtime".into());
        }
        self.bootstrapped = reader.u8()? != 0;
        self.shared_state.borrow_mut().read_snapshot(reader)
    }
}

impl quench_runtime::snapshot::Snap for CommonJsCache {
    fn snap(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        let (tag, root) = match *self {
            Self::Bootstrap(root) => (false, root),
            Self::Module(root) => (true, root),
        };
        writer.bool(tag);
        writer.root(root)
    }
    fn unsnap(
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<Self> {
        let module = match reader.u8()? {
            0 => false,
            1 => true,
            _ => return Err("invalid snapshot flag".into()),
        };
        Ok(if module {
            Self::Module(reader.root()?)
        } else {
            Self::Bootstrap(reader.root()?)
        })
    }
}
