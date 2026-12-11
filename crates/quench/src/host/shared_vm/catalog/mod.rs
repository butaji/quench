//! The host-operation catalog, one part per domain. Each part appends its families and
//! passes the catalog on (`stream!` through `fs!`); `node_bindings!` projects the whole.

use super::marked_operation;
use super::operation_index::{self, bootstrap_abi, operation_abi, operation_bits};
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

/// Pushes a `global` operation's identity, by its mark; a `method` names no global.
macro_rules! global_operation {
    (global $name:literal, $globals:ident) => {
        $globals.push(marked_operation!($name).id())
    };
    (method $name:literal, $globals:ident) => {};
}

/// Whether an operation runs beside a lane's frameless activations
/// (`host_function_runs_beside_activations`): the `beside` mark after its length.
macro_rules! beside_flag {
    () => {
        false
    };
    (beside) => {
        true
    };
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
/// `SCOPE "NAME" (LENGTH[, beside]) => CALLBACK [row ..]`, with its callback path relative
/// to the family's root. Entries keep catalog order, which is each operation's identity.
macro_rules! node_bindings {
    (; $( family $root:path { $( $(#[$attribute:meta])* $scope:ident $name:literal ($length:literal $(, $beside:ident)?) => $($callback:ident)::+ $([row $kind:ident($($argument:expr),*)])? ),* $(,)? } )*) => {
        /// Each operation's declared row, by index (`host_row!`).
        pub(in crate::host::shared_vm) const OPERATION_ROWS: &[Option<quench_runtime::staged::host_rows::HostRow>] = &[
            $($($(#[$attribute])* host_row!($($kind($($argument),*))?)),*),*
        ];
        pub(in crate::host::shared_vm) const OPERATION_DESCRIPTORS: &[HostFunctionDescriptor] = &[
            $($($(#[$attribute])* HostFunctionDescriptor {
                name: $name,
                length: $length,
                global: quench_runtime::host_functions!(@global $scope $name),
            }),*),*
        ];
        const BESIDE_OPERATION_WORDS: usize = OPERATION_DESCRIPTORS.len().div_ceil(u64::BITS as usize);
        pub(in crate::host::shared_vm) const BESIDE_OPERATIONS: [u64; BESIDE_OPERATION_WORDS] = operation_bits(&[
            $($($(#[$attribute])* beside_flag!($($beside)?)),*),*
        ]);
        pub(crate) const BOOTSTRAP_ABI: u64 = bootstrap_abi(&[
            crate::host::startup_snapshot::BOOTSTRAP_SCHEMA_VERSION,
            cfg!(quench_icu) as u64, cfg!(quench_openssl_provider) as u64,
            $($($(#[$attribute])* const { operation_abi(stringify!($scope), $name, $length, concat!(stringify!($root) $(, "::", stringify!($callback))+)) }),*),*
        ]);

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
        pub(in crate::host::shared_vm) fn global_operations() -> Vec<quench_runtime::HostFunctionId> {
            let mut globals = Vec::new();
            $($($(#[$attribute])* global_operation!($scope $name, globals);)*)*
            globals
        }

        /// Each operation's callback path, by index: the module that implements it.
        pub const OPERATION_CALLBACK_PATHS: &[&str] = &[$($($(#[$attribute])* concat!(stringify!($root) $(, "::", stringify!($callback))+)),*),*];
    };
}

stream! { events, process, module, util, net, crypto, fs, node_bindings; }
