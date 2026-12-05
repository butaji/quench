//! Shared-runtime Node host state and entry configuration.

use std::cell::RefCell;
use std::rc::Rc;

/// Non-empty `NODE_OPTIONS` from the process environment.
pub(crate) fn node_options() -> Option<String> {
    std::env::var("NODE_OPTIONS")
        .ok()
        .filter(|value| !value.is_empty())
}

mod armed;
pub(crate) use armed::{Armed, Hooks, Teardown};
mod capabilities;
mod configure;
mod entry;
mod handles;
mod poll;
mod snapshot;

pub use capabilities::{HostCapabilities, HostPoller, HostPollers, unlinked_operation};
pub(crate) use entry::{CommonJsCache, CommonJsEntry, InlineSource};
pub(crate) use handles::{
    ChildHandlePhase, ChildProcessEvent, LazyState, NetSocket, SharedChildProcess,
};
pub(crate) use poll::{POLL_SLOTS, PollSlot, PollSource};

/// Output callback owned by the canonical Node host boundary.
pub type NodeOutputSink = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

#[cfg(feature = "native-execution")]
pub type NativeProgramResolver =
    dyn FnMut(
        &str,
        &[&str],
    )
        -> Result<Option<quench_runtime::NativeJsProgram>, quench_runtime::NativeSourceError>;

pub struct NodeHost {
    #[cfg(feature = "native-execution")]
    pub(crate) module_assets: crate::aot::ModuleAssetState,
    #[cfg(feature = "native-execution")]
    pub(crate) native_program_resolver: Option<Box<NativeProgramResolver>>,
    /// Compiled library modules kept across runs (`compile_cache`).
    pub(crate) compile_cache: crate::host::compile_cache::CompileCache,
    /// Whether bootstrap has finished (`Host::initialize`, or `Host::resume` from a startup
    /// snapshot): bootstrap's own programs decode back to back (`cached_program_decoded`).
    pub(crate) bootstrapped: bool,
    pub(crate) shared_state: Rc<RefCell<SharedNodeState>>,
    /// The host services this executable links (`with_capabilities`).
    pub(crate) capabilities: HostCapabilities,
    pub(crate) commonjs_entry: Option<CommonJsEntry>,
    pub(crate) inline_source: InlineSource,
    pub(crate) eval_builtin_globals: bool,
    /// Node's default argument slice uses the normalized, nonempty eval source.
    pub(crate) eval_source_nonempty: bool,
    /// `--print`'s source, which the host evaluates as the entry (`eval_globals_shared_vm::print`).
    pub(crate) eval_print: Option<String>,
    /// Whether CommonJS eval source binds `crypto` to `node:crypto` (`names_crypto`).
    pub(crate) eval_crypto: bool,
    pub(crate) net_pending_writes: Vec<(u64, Vec<u8>, bool)>,
    pub(crate) net_pending_ends: Vec<(u64, bool)>,
    pub(crate) net_pending_destroys: Vec<(u64, bool)>,
    /// The kind of startup snapshot this host builds, ending `initialize` at its point.
    pub(crate) building_snapshot: Option<crate::host::startup_snapshot::SnapshotKind>,
    /// Builtins a snapshot under construction loads beyond its kind's: an AOT image's
    /// snapshot keeps the builtins its program graph names, built at compile time.
    pub(crate) snapshot_builtins: Vec<String>,
    /// Each referrer's resolved import specifiers (`NodeHost::import_location`).
    pub(crate) resolved_imports: rustc_hash::FxHashMap<
        Box<str>,
        rustc_hash::FxHashMap<Box<str>, Rc<crate::host::shared_vm::ImportLocation>>,
    >,
    /// The files `require(esm)` loaded as modules. Node's module map then serves an `import`
    /// of one of them, even under an extension the loader has no format for.
    pub(crate) esm_required: rustc_hash::FxHashSet<std::path::PathBuf>,
}

impl NodeHost {
    /// `path`'s real path through the loaders' known-real paths (`real_path`); a path that
    /// cannot be resolved is returned as it is.
    pub(crate) fn real_path(&mut self, path: std::path::PathBuf) -> std::path::PathBuf {
        crate::host::real_path::real_path(&path).unwrap_or(path)
    }
}

impl SharedNodeState {
    /// The release hooks of each state its module wrote, in teardown order (`Armed`).
    pub(crate) fn armed_hooks(&self) -> impl Iterator<Item = Hooks> {
        [
            self.tls_contexts.hooks(),
            self.crypto_secret_jobs.hooks(),
            self.crypto_key_material.hooks(),
            #[cfg(quench_openssl_provider)]
            self.crypto_signatures.hooks(),
            #[cfg(quench_openssl_provider)]
            self.crypto_hashes.hooks(),
            #[cfg(quench_openssl_provider)]
            self.crypto.hooks(),
        ]
        .into_iter()
        .flatten()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NetServerPhase {
    PendingListen,
    Listening,
    Closing,
}

pub(crate) struct NetServer {
    pub(crate) root: quench_runtime::RootId,
    pub(crate) listener: u64,
    pub(crate) connections: std::collections::HashSet<u64>,
    pub(crate) phase: NetServerPhase,
}

/// Host-owned state and lifecycle data for the shared VM path.
pub(crate) struct SharedNodeState {
    pub(crate) vm_scripts: crate::modules::contextify_shared_vm::State,
    pub(crate) async_hooks: crate::modules::async_hooks_state::SharedAsyncHooksState,
    pub(crate) native_tasks: crate::modules::native_task_pool::Pool,
    pub(crate) dns: crate::modules::cares_binding::State,
    pub(crate) performance_native: crate::modules::performance_binding_shared_vm::State,
    pub(crate) scheduler: crate::modules::shared_event_loop::SharedEventLoop,
    pub(crate) fs: crate::modules::fs_state::FsState,
    pub(crate) fs_watch: crate::modules::fs_watch_shared_vm::State,
    pub(crate) tls_contexts: Armed<crate::modules::tls_shared_vm::contexts::State>,
    /// The `node:sqlite` engine's handles (`sqlite_shared_vm::State`).
    pub(crate) sqlite: LazyState,
    #[cfg(quench_icu)]
    pub(crate) icu_converters: crate::modules::icu_binding_shared_vm::State,
    pub(crate) fs_classes: crate::modules::fs_shared_vm::classes::State,
    pub(crate) fs_stat_watch: crate::modules::fs_stat_watch_shared_vm::State,
    pub(crate) cwd: crate::modules::process_state::ProcessCwd,
    pub(crate) module_parent_api: Option<quench_runtime::RootId>,
    pub(crate) active_esm_requires: rustc_hash::FxHashMap<String, quench_runtime::RootId>,
    pub(crate) module_require_trace_active: bool,
    pub(crate) builtin_cache: rustc_hash::FxHashMap<String, quench_runtime::RootId>,
    /// Buffer's allocation pool while the host holds it for `buffer.js` to adopt.
    pub(crate) buffer_pool: crate::modules::buffer_shared_vm::PoolOwner,
    pub(crate) commonjs_cache: Option<CommonJsCache>,
    pub(crate) event_targets_api: Option<quench_runtime::RootId>,
    pub(crate) trace: crate::modules::trace_state::TraceState,
    pub(crate) util_intrinsics: Option<crate::modules::util_shared_vm::UtilIntrinsics>,
    pub(crate) node_error_api: Option<crate::modules::node_errors_shared_vm::NodeErrorApi>,
    /// Immutable startup arguments used to build guest process.argv.
    pub(crate) process_argv: crate::modules::process_state::ProcessArgs,
    pub(crate) process_control: crate::modules::process_state::ProcessControl,
    pub(crate) process_signals: crate::modules::process_signals_state::SignalState,
    pub(crate) stdin: crate::modules::process_stdin_shared_vm::State,
    pub(crate) process_ipc: crate::modules::child_process_ipc_shared_vm::State,
    pub(crate) node_test: crate::modules::test_runner::State,
    pub(crate) cluster: crate::modules::cluster::State,
    /// The application module graph under `--hmr` (`crate::host::hmr`).
    pub(crate) hmr: Option<crate::host::hmr::HmrState>,
    /// REPL inputs evaluated so far: each is the resource `REPL<n>`.
    pub(crate) repl_resources: u32,
    #[cfg(quench_openssl_provider)]
    pub(crate) crypto_hashes: Armed<crate::modules::crypto_hash_shared_vm::State>,
    pub(crate) crypto_key_material: Armed<crate::modules::crypto_key_material_shared_vm::State>,
    #[cfg(quench_openssl_provider)]
    pub(crate) crypto: Armed<crate::modules::crypto_node::State>,
    #[cfg(quench_openssl_provider)]
    pub(crate) crypto_signatures: Armed<crate::modules::crypto_signature_shared_vm::State>,
    pub(crate) crypto_secret_jobs: Armed<crate::modules::crypto_secret_job_shared_vm::State>,
    pub(crate) zlib_native: crate::modules::zlib_native_shared_vm::State,
    pub(crate) messaging: crate::modules::worker_shared_vm::State,
    /// Pure-Rust resolver channels for `cares_wrap` when c-ares is not linked.
    pub(crate) dns_channels: crate::modules::dns_shared_vm::State,
    pub(crate) serdes: crate::modules::serdes_shared_vm::State,
    pub(crate) unhandled_rejection_mode: crate::modules::process_state::UnhandledRejectionMode,
    pub(crate) output: Option<NodeOutputSink>,
    /// Optional stdout-only sink. Worker stdio pipes use this to keep stdout
    /// separate from diagnostic and stderr output.
    pub(crate) stdout_output: Option<NodeOutputSink>,
    pub(crate) net_auto_select_family_attempt_timeout: u64,
    pub(crate) net_auto_select_family: bool,
    pub(crate) process_module: Option<quench_runtime::RootId>,
    pub(crate) process_capture_state: Option<quench_runtime::RootId>,
    pub(crate) path_module: Option<quench_runtime::RootId>,
    pub(crate) timer_handle_api: Option<crate::modules::timers_shared_vm::TimerHandleApi>,
    /// The emitter configuration's fixed keys and constructor (`event_constructor_shared_vm`).
    pub(crate) emitter_keys: Option<crate::modules::event_constructor_shared_vm::EmitterKeys>,
    /// The internal invocation every receiverless next tick shares (`queue_next_tick`).
    pub(crate) tick_invocation: Option<quench_runtime::RootId>,
    /// The string `"error"`, which every EventEmitter `emit` compares its event with.
    pub(crate) error_event_name: Option<quench_runtime::RootId>,
    /// The `stream` module's symbols, classes and scheduled operations (`stream_shared_vm`).
    pub(crate) stream_intrinsics: Option<crate::modules::stream_shared_vm::Intrinsics>,
    /// The high water marks `stream.getDefaultHighWaterMark` returns.
    pub(crate) stream_high_water_marks:
        crate::modules::stream_shared_vm::state::DefaultHighWaterMarks,
    pub(crate) timer_duration_warnings: crate::modules::timers_shared_vm::TimerDurationWarnings,
    /// Invocation flags supplied by the embedder for this logical process.
    pub(crate) exec_argv: Vec<String>,
    pub(crate) cli_options: crate::modules::cli_options::CliOptions,
    pub(crate) report_config: crate::modules::report_configuration_shared_vm::State,
    initial_node_options: Option<String>,
    initial_pending_deprecation: bool,
    pub(crate) diagnostics: crate::modules::diagnostics_channel_shared_vm::SharedDiagnosticsState,
    pub(crate) http: crate::modules::http_shared_vm::State,
    pub(crate) http2: crate::modules::http2_shared_vm::State,
    /// The socket transport, made only when the program can create a socket.
    pub(crate) tcp: crate::modules::net_shared_vm::Transport,
    pub(crate) net_sockets: std::collections::HashMap<u64, NetSocket>,
    pub(crate) net_closing_sockets: std::collections::HashMap<u64, quench_runtime::RootId>,
    pub(crate) net_socket_close_completed: Option<quench_runtime::RootId>,
    pub(crate) udp: crate::modules::udp_binding::State,
    pub(crate) native_async_wrap: crate::modules::native_async_wrap::State,
    pub(crate) native_pipe: crate::modules::pipe_binding::State,
    pub(crate) native_stream: crate::modules::stream_binding::State,
    pub(crate) native_tcp_listeners: std::collections::HashMap<u64, quench_runtime::RootId>,
    pub(crate) net_servers: std::collections::HashMap<u64, NetServer>,
    pub(crate) child_process_shell_args_warning_emitted: bool,
    pub(crate) child_processes: std::collections::HashMap<u64, SharedChildProcess>,
    pub(crate) net_socket_constructor: Option<quench_runtime::RootId>,
    pub(crate) net_handle_owner_symbol: Option<quench_runtime::RootId>,
    pub(crate) net_server_on_connection: Option<quench_runtime::RootId>,
    pub(crate) net_handle_onclose_symbol: Option<quench_runtime::RootId>,
    pub(crate) net_socket_option_keys: Option<quench_runtime::RootId>,
    pub(crate) net_handle_identities: Vec<(quench_runtime::HostWeakRoot, u64)>,
    pub(crate) net_handle_close_callbacks: std::collections::HashMap<u64, quench_runtime::RootId>,
    /// The I/O sources the event loop polls (`process_shared_vm::poll_io`), each set by its
    /// module when it first gets work, so a program that never opens one links none of its
    /// code. Run-time state: a startup snapshot holds no source with work.
    pub(crate) poll_sources: [Option<PollSource>; POLL_SLOTS],
}

impl SharedNodeState {
    fn new(
        fs: crate::modules::fs_state::FsState,
        cwd: crate::modules::process_state::ProcessCwd,
        process_argv: crate::modules::process_state::ProcessArgs,
        process_control: crate::modules::process_state::ProcessControl,
        async_identity: crate::modules::async_hooks_state::AsyncIdentity,
    ) -> Self {
        Self {
            vm_scripts: Default::default(),
            async_hooks: crate::modules::async_hooks_state::SharedAsyncHooksState::new(
                async_identity,
            ),
            native_tasks: Default::default(),
            dns: Default::default(),
            performance_native: Default::default(),
            scheduler: crate::modules::shared_event_loop::SharedEventLoop::new(),
            fs,
            fs_watch: crate::modules::fs_watch_shared_vm::State::default(),
            tls_contexts: Armed::default(),
            sqlite: LazyState::default(),
            #[cfg(quench_icu)]
            icu_converters: crate::modules::icu_binding_shared_vm::State::default(),
            fs_classes: crate::modules::fs_shared_vm::classes::State::default(),
            fs_stat_watch: crate::modules::fs_stat_watch_shared_vm::State::default(),
            cwd,
            builtin_cache: Default::default(),
            buffer_pool: Default::default(),
            commonjs_cache: None,
            module_parent_api: None,
            active_esm_requires: Default::default(),
            module_require_trace_active: false,
            event_targets_api: None,
            util_intrinsics: None,
            node_error_api: None,
            trace: crate::modules::trace_state::TraceState::default(),
            process_argv,
            process_control,
            // SignalState carries resources on Linux and is a unit state elsewhere.
            #[allow(clippy::default_constructed_unit_structs)]
            process_signals: crate::modules::process_signals_state::SignalState::default(),
            stdin: crate::modules::process_stdin_shared_vm::State::default(),
            process_ipc: crate::modules::child_process_ipc_shared_vm::State::default(),
            node_test: crate::modules::test_runner::State::default(),
            cluster: crate::modules::cluster::State::default(),
            hmr: None,
            repl_resources: 0,
            #[cfg(quench_openssl_provider)]
            crypto_hashes: Armed::default(),
            #[cfg(quench_openssl_provider)]
            crypto: Armed::default(),
            crypto_key_material: Armed::default(),
            #[cfg(quench_openssl_provider)]
            crypto_signatures: Armed::default(),
            crypto_secret_jobs: Armed::default(),
            zlib_native: crate::modules::zlib_native_shared_vm::State::default(),
            messaging: crate::modules::worker_shared_vm::State::default(),
            dns_channels: crate::modules::dns_shared_vm::State::default(),
            serdes: crate::modules::serdes_shared_vm::State::default(),
            unhandled_rejection_mode: crate::modules::process_state::UnhandledRejectionMode::Throw,
            output: None,
            stdout_output: None,
            net_auto_select_family: crate::modules::net_config::DEFAULT_AUTO_SELECT_FAMILY,
            net_auto_select_family_attempt_timeout:
                crate::modules::net_config::DEFAULT_AUTO_SELECT_FAMILY_ATTEMPT_TIMEOUT,
            process_module: None,
            process_capture_state: None,
            path_module: None,
            timer_handle_api: None,
            tick_invocation: None,
            error_event_name: None,
            stream_intrinsics: None,
            stream_high_water_marks: Default::default(),
            emitter_keys: None,
            timer_duration_warnings: Default::default(),
            exec_argv: Vec::new(),
            cli_options: Default::default(),
            report_config: Default::default(),
            initial_node_options: node_options(),
            initial_pending_deprecation: std::env::var("NODE_PENDING_DEPRECATION").as_deref()
                == Ok("1"),
            diagnostics:
                crate::modules::diagnostics_channel_shared_vm::SharedDiagnosticsState::default(),
            http: crate::modules::http_shared_vm::State::new(),
            http2: crate::modules::http2_shared_vm::State::new(),
            tcp: crate::modules::net_shared_vm::Transport::new(),
            net_sockets: std::collections::HashMap::new(),
            net_closing_sockets: std::collections::HashMap::new(),
            net_socket_close_completed: None,
            udp: Default::default(),
            native_async_wrap: Default::default(),
            native_pipe: Default::default(),
            native_stream: Default::default(),
            native_tcp_listeners: std::collections::HashMap::new(),
            net_servers: std::collections::HashMap::new(),
            child_process_shell_args_warning_emitted: false,
            child_processes: std::collections::HashMap::new(),
            net_socket_constructor: None,
            net_handle_owner_symbol: None,
            net_server_on_connection: None,
            net_handle_onclose_symbol: None,
            net_socket_option_keys: None,
            net_handle_identities: Vec::new(),
            net_handle_close_callbacks: std::collections::HashMap::new(),
            poll_sources: [None; POLL_SLOTS],
        }
    }
}

impl NodeHost {
    #[cfg(feature = "native-execution")]
    pub(crate) fn accepts_native_bootstrap(&self) -> bool {
        let state = self.shared_state.borrow();
        state.exec_argv.is_empty()
            && state.initial_node_options.is_none()
            && !state.initial_pending_deprecation
            && crate::host::startup_snapshot::native_bootstrap_environment_is_compatible()
    }

    pub(crate) fn capabilities(&self) -> HostCapabilities {
        self.capabilities
    }

    /// A host whose every operation is linked.
    pub fn new(argv: Vec<String>) -> Self {
        #[cfg(feature = "source")]
        crate::host::shared_vm::enable_dynamic_source();
        #[cfg(feature = "source")]
        crate::host::shared_vm::enable_wasm();
        Self::with_capabilities(argv, HostCapabilities::all())
    }

    /// A host that links exactly `capabilities`.
    pub fn with_capabilities(argv: Vec<String>, capabilities: HostCapabilities) -> Self {
        #[cfg(feature = "profile-memory")]
        crate::shared_run::profile_startup_boundary("node_host_begin");
        create_test_runner_tmp_parent();
        let shared = startup_shared_state(argv);
        Self {
            capabilities,
            #[cfg(feature = "native-execution")]
            module_assets: Default::default(),
            compile_cache: crate::host::compile_cache::CompileCache::from_environment(),
            #[cfg(feature = "native-execution")]
            native_program_resolver: None,
            bootstrapped: false,
            shared_state: Rc::new(RefCell::new(shared)),
            commonjs_entry: None,
            inline_source: InlineSource::default(),
            eval_builtin_globals: false,
            eval_source_nonempty: false,
            eval_print: None,
            eval_crypto: false,
            resolved_imports: Default::default(),
            esm_required: Default::default(),
            net_pending_writes: Vec::new(),
            net_pending_ends: Vec::new(),
            net_pending_destroys: Vec::new(),
            building_snapshot: None,
            snapshot_builtins: Vec::new(),
        }
    }

    /// Select Node's Script/Module parse goal from its filename and package type.
    pub fn source_kind(path: &std::path::Path) -> Result<quench_runtime::SourceKind, String> {
        super::shared_vm::source_kind(path)
    }

    pub(crate) fn shared_state(&self) -> Rc<RefCell<SharedNodeState>> {
        self.shared_state.clone()
    }

    /// Exit code recorded by `process.exit`, if any.
    pub fn exit_code(&self) -> Option<i32> {
        self.shared_state.borrow().process_control.exit_code()
    }
}

/// The Node test common/tmpdir helper exposes a per-process host path. Under the test runner,
/// materialize that parent at host construction so fixtures can create files there even when
/// the helper's JS-side refresh hook is absent from a reduced bootstrap realm. Other runs create
/// nothing: every process had left an empty directory in /tmp.
fn create_test_runner_tmp_parent() {
    if std::env::var_os(crate::shared_run::CHILD_RUNNER_ENV).is_some() {
        let tmp = std::path::PathBuf::from(format!("/tmp/quench-{}", std::process::id()));
        let _ = std::fs::create_dir_all(tmp);
    }
}

/// The state a host starts with, from its arguments and the process it runs in.
fn startup_shared_state(argv: Vec<String>) -> SharedNodeState {
    let fs = crate::modules::fs_state::FsState::new();
    let argv = crate::modules::process_state::ProcessArgs::new(argv);
    let async_identity = crate::modules::async_hooks_state::AsyncIdentity::new();
    #[cfg(feature = "profile-memory")]
    crate::shared_run::profile_startup_boundary("node_host_arguments_ready");
    let process_control = crate::modules::process_state::ProcessControl::new();
    #[cfg(feature = "profile-memory")]
    crate::shared_run::profile_startup_boundary("node_host_process_control_ready");
    let cwd = crate::modules::process_state::ProcessCwd::from_current_directory();
    #[cfg(feature = "profile-memory")]
    crate::shared_run::profile_startup_boundary("node_host_cwd_ready");
    SharedNodeState::new(fs, cwd, argv, process_control, async_identity)
}

mod reset;

#[cfg(test)]
mod tests;
