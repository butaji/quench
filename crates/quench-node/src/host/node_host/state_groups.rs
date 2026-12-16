//! The groups of `SharedNodeState` whose fields all start at their defaults.

use super::{Armed, CommonJsCache};
use quench_stack::lazy::{Fresh, Lazy};

/// The per-module states that start empty and fill as the program loads each module.
#[derive(Default)]
pub(crate) struct ModuleStates {
    pub(crate) vm_scripts: crate::modules::contextify_shared_vm::State,
    pub(crate) dns: crate::modules::cares_binding::State,
    pub(crate) fs_watch: crate::modules::fs_watch_shared_vm::State,
    pub(crate) tls_contexts: Armed<crate::modules::tls_shared_vm::contexts::State>,
    /// The `node:sqlite` engine's handles, made on the module's first use.
    pub(crate) sqlite: Lazy<Fresh<crate::modules::sqlite_shared_vm::State>>,
    #[cfg(quench_icu)]
    pub(crate) icu_converters: crate::modules::icu_binding_shared_vm::State,
    pub(crate) fs_classes: crate::modules::fs_shared_vm::classes::State,
    pub(crate) fs_stat_watch: crate::modules::fs_stat_watch_shared_vm::State,
    pub(crate) stdin: crate::modules::process_stdin_shared_vm::State,
    pub(crate) node_test: crate::modules::test_runner::State,
    pub(crate) cluster: crate::modules::cluster::State,
    #[cfg(quench_openssl_provider)]
    pub(crate) crypto_hashes: Armed<crate::modules::crypto_hash_shared_vm::State>,
    pub(crate) crypto_key_material: Armed<crate::modules::crypto_key_material_shared_vm::State>,
    #[cfg(quench_openssl_provider)]
    pub(crate) crypto: Armed<crate::modules::crypto_node::State>,
    #[cfg(quench_openssl_provider)]
    pub(crate) crypto_signatures: Armed<crate::modules::crypto_signature_shared_vm::State>,
    pub(crate) crypto_secret_jobs: Armed<crate::modules::crypto_secret_job_shared_vm::State>,
    pub(crate) messaging: crate::modules::worker_shared_vm::State,
    /// Pure-Rust resolver channels for `cares_wrap` when c-ares is not linked.
    pub(crate) dns_channels: crate::modules::dns_shared_vm::State,
    pub(crate) serdes: crate::modules::serdes_shared_vm::State,
    pub(crate) diagnostics: crate::modules::diagnostics_channel_shared_vm::SharedDiagnosticsState,
    pub(crate) udp: crate::modules::udp_binding::State,
    /// Buffer's allocation pool while the host holds it for `buffer.js` to adopt.
    pub(crate) buffer_pool: crate::modules::buffer_shared_vm::PoolOwner,
    pub(crate) trace: crate::modules::trace_state::TraceState,
}

/// JS values the host roots once and reuses: module and error APIs, the builtin cache, the event and timer constructors.
#[derive(Default)]
pub(crate) struct CachedApis {
    pub(crate) module_parent_api: Option<quench_runtime::RootId>,
    pub(crate) active_esm_requires: rustc_hash::FxHashMap<String, quench_runtime::RootId>,
    pub(crate) builtin_cache: rustc_hash::FxHashMap<String, quench_runtime::RootId>,
    pub(crate) event_targets_api: Option<quench_runtime::RootId>,
    pub(crate) node_error_api: Option<crate::modules::node_errors_shared_vm::NodeErrorApi>,
    pub(crate) path_module: Option<quench_runtime::RootId>,
    pub(crate) timer_handle_api: Option<crate::modules::timers_shared_vm::TimerHandleApi>,
    /// The emitter configuration's fixed keys and constructor (`event_constructor_shared_vm`).
    pub(crate) emitter_keys: Option<crate::modules::event_constructor_shared_vm::EmitterKeys>,
    /// The internal invocation every receiverless next tick shares (`queue_next_tick`).
    pub(crate) tick_invocation: Option<quench_runtime::RootId>,
    /// The string `"error"`, which every EventEmitter `emit` compares its event with.
    pub(crate) error_event_name: Option<quench_runtime::RootId>,
}

/// The module loader's bookkeeping: the CommonJS cache, require tracing, `--hmr` and REPL inputs.
#[derive(Default)]
pub(crate) struct LoaderState {
    pub(crate) commonjs_cache: Option<CommonJsCache>,
    pub(crate) module_require_trace_active: bool,
    /// The application module graph under `--hmr` (`crate::host::hmr`).
    pub(crate) hmr: Option<crate::host::hmr::HmrState>,
    /// REPL inputs evaluated so far: each is the resource `REPL<n>`.
    pub(crate) repl_resources: u32,
}
