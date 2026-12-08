//! The Node host's part of a bootstrap snapshot (`quench_runtime::Runtime::build_snapshot`), which
//! a native image (`quench compile`) is built from: the host state a bootstrapped VM's heap is
//! bound to. A snapshot is taken at one point of
//! `NodeHost::initialize`, before anything of the process's own (its options, its entry, its
//! IPC channel) is installed; a restored host continues from there (`Host::resume`).
//!
//! Every field of the host is either written here (the guest handles the bootstrap cached),
//! the restoring process's own (its arguments, descriptors, clocks and channels), or required
//! empty at the snapshot point (sockets, timers, pending work), so a field added later does
//! not compile until it is given one of those places.

use crate::modules::js::node_host;

/// Bump when the serialized host state or its bootstrap/resume invariants change.
pub(crate) const BOOTSTRAP_SCHEMA_VERSION: u64 = 7;

mod host_snap;
pub(crate) use host_snap::{host_snap_struct, HostSnap};

/// Refuses a snapshot unless `quiescent`: the named state must be empty at the snapshot point.
pub(crate) fn require_quiescent(quiescent: bool, what: &str) -> Result<(), String> {
    if quiescent {
        Ok(())
    } else {
        Err(format!("startup snapshot taken with {what} in use"))
    }
}

/// Snapshot methods for a state each of whose fields must be empty at the snapshot point:
/// the snapshot writes nothing for it, and a restored process keeps its own, fresh one.
macro_rules! host_snap_empty {
    ($ty:ty { $($field:ident),* $(,)? } $what:literal) => {
        impl $ty {
            pub(crate) fn write_snapshot(&self, _: &mut quench_runtime::SnapshotWriter<'_>) -> Result<(), String> {
                let Self { $($field),* } = self;
                $crate::host::startup_snapshot::require_quiescent(true $(&& $field.is_empty())*, $what)
            }
            pub(crate) fn read_snapshot(&mut self, _: &mut quench_runtime::SnapshotReader<'_, '_>) -> Result<(), String> {
                Ok(())
            }
        }
    };
}
pub(crate) use host_snap_empty;

/// Snapshot methods for a state written whole, each field by its `HostSnap`.
macro_rules! host_snap_state {
    ($ty:ty { $($field:ident),* $(,)? }) => {
        $crate::host::startup_snapshot::host_snap_struct!($ty { $($field),* });
        impl $ty {
            pub(crate) fn write_snapshot(&self, writer: &mut quench_runtime::SnapshotWriter<'_>) -> Result<(), String> {
                $crate::host::startup_snapshot::HostSnap::write(self, writer)
            }
            pub(crate) fn read_snapshot(&mut self, reader: &mut quench_runtime::SnapshotReader<'_, '_>) -> Result<(), String> {
                *self = $crate::host::startup_snapshot::HostSnap::read(reader)?;
                Ok(())
            }
        }
    };
}
pub(crate) use host_snap_state;

/// Environment variables that give the process a channel of its own (an IPC descriptor): a
/// native image's bootstrap is built and restored without them.
const REFUSED_VARIABLES: &[&str] = &["NODE_CHANNEL_FD", "NODE_CHANNEL_SERIALIZATION_MODE"];
/// Process inputs rebound by `Host::resume`, rather than captured in the image.
const REBOUND_VARIABLES: &[&str] = &["HOME"];
/// Environment variables the bootstrap reads before the snapshot point: a native image's
/// bootstrap is built without them, and restored only where they are unset.
const KEYED_VARIABLES: &[&str] = &[
    "NODE_OPTIONS",
    "NODE_PENDING_DEPRECATION",
    "NODE_DEBUG",
    "NODE_PATH",
];

/// The compiler's canonical bootstrap has no process-specific configuration. The same
/// dependency lists select that input; restoration permits inputs rebound on resume.
pub(crate) fn native_bootstrap_environment_is_neutral() -> bool {
    REBOUND_VARIABLES
        .iter()
        .all(|name| std::env::var_os(name).is_none())
        && native_bootstrap_environment_is_compatible()
}

#[cfg(feature = "native-execution")]
/// Configuration still captured by the image must match at the restoration edge.
pub(crate) fn native_bootstrap_environment_is_compatible() -> bool {
    KEYED_VARIABLES
        .iter()
        .chain(REFUSED_VARIABLES)
        .all(|name| std::env::var_os(name).is_none())
}

pub(crate) fn neutralize_native_bootstrap_environment(command: &mut std::process::Command) {
    for name in KEYED_VARIABLES
        .iter()
        .chain(REFUSED_VARIABLES)
        .chain(REBOUND_VARIABLES)
    {
        command.env_remove(name);
    }
}
/// The Node builtins a `Preloaded` snapshot loads, as Node's own startup snapshot does: the
/// modules nearly every program that loads modules loads, whose loading is most of its run.
/// `zlib` costs a restore that loads none of it 0.35 ms (11.61 -> 11.95 ms, 31 interleaved
/// runs, x86_64 VM, 2026-10-23) and saves each package that loads it more: npm scenarios
/// node-fetch 50.0 -> 44.1 ms, axios 108.2 -> 96.9, minizlib 34.0 -> 30.4.
const PRELOADED_BUILTINS: &[&str] = &[
    "events",
    "buffer",
    "util",
    "path",
    "fs",
    "url",
    "timers",
    "querystring",
    "async_hooks",
    "diagnostics_channel",
    "stream",
    "module",
    "child_process",
    "http",
    "zlib",
];

/// What a bootstrap snapshot holds beyond the bootstrap. A restore decodes everything a snapshot
/// holds (heap, programs, shapes, atoms), so its builtins cost every process that restores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SnapshotKind {
    /// The bootstrap alone.
    Bootstrap,
    /// The bootstrap with `PRELOADED_BUILTINS` loaded.
    Preloaded,
}

impl SnapshotKind {
    fn builtins(self) -> &'static [&'static str] {
        match self {
            Self::Bootstrap => &[],
            Self::Preloaded => PRELOADED_BUILTINS,
        }
    }
}

/// Refuses a read of the process's own state while a snapshot is built: what the snapshot
/// keeps must not depend on the process that built it.
pub(crate) fn refuse_process_state(
    context: &mut quench_runtime::NativeContext<'_>,
    what: &str,
) -> Result<(), quench_runtime::RootedError> {
    if node_host(context).building_snapshot.is_some() {
        return Err(quench_runtime::RootedError::host(format!(
            "a startup snapshot cannot keep {what}"
        )));
    }
    Ok(())
}

/// Loads the builtins and makes the lazy globals a snapshot of `kind` keeps, at the snapshot
/// point.
pub(crate) fn preload(
    context: &mut quench_runtime::NativeContext<'_>,
    kind: SnapshotKind,
) -> Result<(), quench_runtime::RootedError> {
    preload_named(context, kind.builtins())
}

pub(crate) fn preload_named(
    context: &mut quench_runtime::NativeContext<'_>,
    builtins: &[&str],
) -> Result<(), quench_runtime::RootedError> {
    let global = context.global_root()?;
    let key = context.string_rooted(crate::host::shared_vm::commonjs::BOOTSTRAP_REQUIRE);
    let require = context.get_property_rooted(global, key)?;
    let undefined = context.undefined();
    for name in builtins {
        context.scoped(|context| {
            let specifier = context.string_rooted(name);
            context
                .call_rooted(require, undefined, &[specifier])
                .map(drop)
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
