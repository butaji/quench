//! The host-operation catalog, one part per domain. Each part appends its families and
//! passes the catalog on (`stream!` through `fs!`); `node_bindings!` projects the whole.

use super::marked_operation;
use super::operation_index;
use quench_runtime::{HostCallback, HostFunctionDescriptor};

mod crypto;
mod events;
mod fs;
mod module;
mod net;
mod process;
mod stream;
mod util;
use {crypto::crypto, events::events, fs::fs, module::module, net::net};
use {process::process, stream::stream, util::util};

/// An operation's declared row (`[row KIND(ARGUMENTS)]` after its callback): the staged row its
/// calls run first (`Host::function_row`), built by `operation_index::host_rows::KIND`.
macro_rules! host_row {
    () => { None };
    ($kind:ident($($argument:expr),*)) => { Some(operation_index::host_rows::$kind($($argument),*)) };
}

/// Keep the AOT reachability mark for each global independent of the
/// descriptor projection. Methods are marked by the code that publishes them.
macro_rules! mark_global {
    (global $name:literal) => {
        let _ = marked_operation!($name).id();
    };
    (method $name:literal) => {};
}

/// `callbacks`, each linked (`Some`): the operation table of a host that keeps every operation.
const fn linked_all<const N: usize>(callbacks: &[HostCallback]) -> [Option<HostCallback>; N] {
    let mut table = [None; N];
    let mut index = 0;
    while index < N {
        table[index] = Some(callbacks[index]);
        index += 1;
    }
    table
}

/// The host-operation catalog's projections. Each `family ROOT { .. }` names the module its
/// operations' callbacks live in once; an entry is
/// `SCOPE "NAME" (LENGTH[, beside|leaf]) => CALLBACK [row ..]` (`leaf`: beside, and no guest code),, with its callback path relative
/// to the family's root. Entries keep catalog order, which is each operation's identity.
macro_rules! node_bindings {
    (; $( family $root:path { $( $(#[$attribute:meta])* $scope:ident $name:literal ($length:literal $(, $beside:ident)?) => $($callback:ident)::+ $([row $kind:ident($($argument:expr),*)])? ),* $(,)? } )*) => {
        /// Each operation's declared row, by index (`host_row!`).
        pub(in crate::host::shared_vm) const OPERATION_ROWS: &[Option<quench_runtime::staged::host_rows::HostRow>] = &[
            $($($(#[$attribute])* host_row!($($kind($($argument),*))?)),*),*
        ];
        pub(in crate::host::shared_vm) const OPERATION_DESCRIPTORS: &[HostFunctionDescriptor] =
            quench_runtime::host_functions!(@descriptors;
                $($($(#[$attribute])* $scope $name ($length) => $($callback)::+),*),*
            );
        quench_runtime::host_functions!(@policies pub(in crate::host::shared_vm) BESIDE_OPERATIONS, OPERATION_DESCRIPTORS;
            $($($(#[$attribute])* quench_runtime::host_functions!(@beside $($beside)?)),*),*
        );
        quench_runtime::host_functions!(@policies pub(in crate::host::shared_vm) LEAF_OPERATIONS, OPERATION_DESCRIPTORS;
            $($($(#[$attribute])* quench_runtime::host_functions!(@leaf $($beside)?)),*),*
        );

        /// Every operation's callback, by index. A constant, not a static: a table built from
        /// it (`NodeHost::with_capabilities`) names only the callbacks it copies, so an image's
        /// table links only the operations it keeps.
        pub const OPERATION_CALLBACKS: &[HostCallback] = &[
            $($($(#[$attribute])* { use $root as family; family::$($callback)::+ as HostCallback }),*),*
        ];

        /// Every operation linked: the operation table of a host that keeps them all
        /// (`HostCapabilities::all`).
        pub const ALL_OPERATIONS: &[Option<HostCallback>] =
            &linked_all::<{ OPERATION_CALLBACKS.len() }>(OPERATION_CALLBACKS);

        /// The operations the runtime installs as globals, each marked (`marked_operation!`).
        pub(in crate::host::shared_vm) fn global_operations() -> std::borrow::Cow<'static, [quench_runtime::HostBinding<'static>]> {
            $($($(#[$attribute])* mark_global!($scope $name);)*)*
            quench_runtime::host_functions!(@global_descriptors OPERATION_DESCRIPTORS)
        }

        const CALLBACK_PATHS: [&str; OPERATION_DESCRIPTORS.len()] = [
            $($($(#[$attribute])* concat!(stringify!($root) $(, "::", stringify!($callback))+)),*),*
        ];
    };
}

stream! { events, process, module, util, net, crypto, fs, node_bindings; }

/// Each operation's callback path, by index: the module that implements it.
pub const OPERATION_CALLBACK_PATHS: &[&str] = &CALLBACK_PATHS;

pub const BOOTSTRAP_ABI: u64 = operation_index::bootstrap_abi(
    crate::host::startup_snapshot::BOOTSTRAP_SCHEMA_VERSION,
    &CALLBACK_PATHS,
);
