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
pub(crate) const BOOTSTRAP_SCHEMA_VERSION: u64 = 12;

/// Refuses a snapshot unless `quiescent`: the named state must be empty at the snapshot point.
pub(crate) fn require_quiescent(quiescent: bool, what: &str) -> quench_runtime::snapshot::SnapshotResult<()> {
    if quiescent {
        Ok(())
    } else {
        Err(format!("startup snapshot taken with {what} in use").into())
    }
}

/// Refuses a snapshot unless `quiescent(state)` holds of the whole state.
pub(crate) fn require_quiescent_of<T>(
    state: &T,
    quiescent: impl FnOnce(&T) -> bool,
    what: &str,
) -> quench_runtime::snapshot::SnapshotResult<()> {
    require_quiescent(quiescent(state), what)
}

/// Snapshot methods for a state written field by field. Each `quiescent` clause must hold at
/// the snapshot point, checked in order, each with its own error text; `quiescent_with` takes
/// a predicate over the whole state instead, and follows the `quiescent` clauses. Each `snapped`
/// field is written, and restored, by its `Snap`, in order; each `cleared` field is emptied on
/// restore. Any other field is the restoring process's own; `field: _` names a field the
/// snapshot skips.
macro_rules! snap_fields {
    (
        $ty:ty { $($(#[$field_attr:meta])* $field:ident $(: $skipped:tt)?),* $(,)? }
        $($(#[$clause_attr:meta])* quiescent($quiescent:expr, $what:literal))*
        $(quiescent_with($with:expr, $with_what:literal))*
        $(snapped($($snapped:ident),* $(,)?))?
        $(cleared($($cleared:ident),* $(,)?))?
    ) => {
        impl $ty {
            pub(crate) fn write_snapshot(
                &self,
                _writer: &mut quench_runtime::snapshot::Writer<'_>,
            ) -> quench_runtime::snapshot::SnapshotResult<()> {
                let Self { $($(#[$field_attr])* $field $(: $skipped)?),* } = self;
                $($(#[$clause_attr])* $crate::host::startup_snapshot::require_quiescent($quiescent, $what)?;)*
                $($crate::host::startup_snapshot::require_quiescent_of(self, $with, $with_what)?;)*
                $($(quench_runtime::snapshot::Snap::snap($snapped, _writer)?;)*)?
                Ok(())
            }
            pub(crate) fn read_snapshot(
                &mut self,
                _reader: &mut quench_runtime::snapshot::Reader<'_>,
            ) -> quench_runtime::snapshot::SnapshotResult<()> {
                $($(self.$cleared.clear();)*)?
                $($(self.$snapped = quench_runtime::snapshot::Snap::unsnap(_reader)?;)*)?
                Ok(())
            }
        }
    };
}
pub(crate) use snap_fields;

/// Snapshot methods for a state each of whose fields must be empty at the snapshot point:
/// the snapshot writes nothing for it, and a restored process keeps its own, fresh one.
macro_rules! snap_empty {
    ($ty:ty { $($field:ident),* $(,)? } $what:literal) => {
        $crate::host::startup_snapshot::snap_fields!($ty { $($field),* } quiescent(true $(&& $field.is_empty())*, $what));
    };
}
pub(crate) use snap_empty;

/// Snapshot methods for a state written whole, each field by its `Snap`.
macro_rules! snap_state {
    ($ty:ty { $($field:ident),* $(,)? }) => {
        quench_runtime::snap_struct!($ty { $($field),* });
        impl $ty {
            pub(crate) fn write_snapshot(&self, writer: &mut quench_runtime::snapshot::Writer<'_>) -> quench_runtime::snapshot::SnapshotResult<()> {
                quench_runtime::snapshot::Snap::snap(self, writer)
            }
            pub(crate) fn read_snapshot(&mut self, reader: &mut quench_runtime::snapshot::Reader<'_>) -> quench_runtime::snapshot::SnapshotResult<()> {
                *self = quench_runtime::snapshot::Snap::unsnap(reader)?;
                Ok(())
            }
        }
    };
}
pub(crate) use snap_state;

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
/// Refuses a read of the process's own state while a snapshot is built: what the snapshot
/// keeps must not depend on the process that built it.
pub(crate) fn refuse_process_state(
    context: &mut quench_runtime::NativeContext<'_>,
    what: &str,
) -> Result<(), quench_runtime::RootedError> {
    if node_host(context).building_snapshot {
        return Err(quench_runtime::RootedError::host(format!(
            "a startup snapshot cannot keep {what}"
        )));
    }
    Ok(())
}

/// Loads `builtins` at the snapshot point, so the snapshot keeps them.
pub(crate) fn preload(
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

