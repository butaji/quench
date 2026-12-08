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

pub use capabilities::{unlinked_operation, HostCapabilities, HostPoller, HostPollers};
pub(crate) use entry::{CommonJsCache, CommonJsEntry, InlineSource};
pub(crate) use handles::{
    ChildHandlePhase, ChildProcessEvent, LazyState, NetSocket, SharedChildProcess,
};
pub(crate) use poll::{PollSlot, PollSource, POLL_SLOTS};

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
    pub(crate) native: Native,
    pub(crate) dns: crate::modules::cares_binding::State,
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
    pub(crate) intrinsics: Intrinsics,
    pub(crate) node_error_api: Option<crate::modules::node_errors_shared_vm::NodeErrorApi>,
    /// Immutable startup arguments used to build guest process.argv.
    pub(crate) process_argv: crate::modules::process_state::ProcessArgs,
    pub(crate) process_control: crate::modules::process_state::ProcessControl,
    pub(crate) process: Process,
    pub(crate) stdin: crate::modules::process_stdin_shared_vm::State,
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
    pub(crate) messaging: crate::modules::worker_shared_vm::State,
    /// Pure-Rust resolver channels for `cares_wrap` when c-ares is not linked.
    pub(crate) dns_channels: crate::modules::dns_shared_vm::State,
    pub(crate) serdes: crate::modules::serdes_shared_vm::State,
    pub(crate) unhandled_rejection_mode: crate::modules::process_state::UnhandledRejectionMode,
    pub(crate) output: Option<NodeOutputSink>,
    /// Optional stdout-only sink. Worker stdio pipes use this to keep stdout
    /// separate from diagnostic and stderr output.
    pub(crate) stdout_output: Option<NodeOutputSink>,
    pub(crate) path_module: Option<quench_runtime::RootId>,
    pub(crate) timer_handle_api: Option<crate::modules::timers_shared_vm::TimerHandleApi>,
    /// The emitter configuration's fixed keys and constructor (`event_constructor_shared_vm`).
    pub(crate) emitter_keys: Option<crate::modules::event_constructor_shared_vm::EmitterKeys>,
    /// The internal invocation every receiverless next tick shares (`queue_next_tick`).
    pub(crate) tick_invocation: Option<quench_runtime::RootId>,
    /// The collection epoch the collected-resource tables were last pruned at (`None` before the
    /// first prune and after the VM heap is replaced, whose epochs restart).
    pub(crate) collected_pruned_epoch: Option<u64>,
    /// The string `"error"`, which every EventEmitter `emit` compares its event with.
    pub(crate) error_event_name: Option<quench_runtime::RootId>,
    /// The high water marks `stream.getDefaultHighWaterMark` returns.
    pub(crate) stream_high_water_marks:
        crate::modules::stream_shared_vm::state::DefaultHighWaterMarks,
    pub(crate) timer_duration_warnings: crate::modules::timers_shared_vm::TimerDurationWarnings,
    /// Invocation flags supplied by the embedder for this logical process.
    pub(crate) exec_argv: Vec<String>,
    pub(crate) config: Config,
    pub(crate) diagnostics: crate::modules::diagnostics_channel_shared_vm::SharedDiagnosticsState,
    pub(crate) http: crate::modules::http_shared_vm::State,
    pub(crate) http2: crate::modules::http2_shared_vm::State,
    /// The socket transport, made only when the program can create a socket.
    pub(crate) tcp: crate::modules::net_shared_vm::Transport,
    pub(crate) net: Net,
    pub(crate) udp: crate::modules::udp_binding::State,
    pub(crate) child_process_shell_args_warning_emitted: bool,
    pub(crate) child_processes: std::collections::HashMap<u64, SharedChildProcess>,
    /// The I/O sources the event loop polls (`process_shared_vm::poll_io`), each set by its
    /// module when it first gets work, so a program that never opens one links none of its
    /// code. Run-time state: a startup snapshot holds no source with work.
    pub(crate) poll_sources: [Option<PollSource>; POLL_SLOTS],
}

/// The native bindings' task pool, handles and module states.
#[derive(Default)]
pub(crate) struct Native {
    pub(crate) tasks: crate::modules::native_task_pool::Pool,
    pub(crate) performance: crate::modules::performance_binding_shared_vm::State,
    pub(crate) async_wrap: crate::modules::native_async_wrap::State,
    pub(crate) pipe: crate::modules::pipe_binding::State,
    pub(crate) stream: crate::modules::stream_binding::State,
    pub(crate) tcp_listeners: std::collections::HashMap<u64, quench_runtime::RootId>,
    pub(crate) zlib: crate::modules::zlib_native_shared_vm::State,
    /// `fs` reads and stats running on native workers, by poll slot.
    pub(crate) fs_offload: crate::modules::fs_shared_vm::offload::Table,
}

/// The bootstrap's intrinsics of `node:util` and `node:stream`.
#[derive(Default)]
pub(crate) struct Intrinsics {
    pub(crate) util: Option<crate::modules::util_shared_vm::UtilIntrinsics>,
    /// The `stream` module's symbols, classes and scheduled operations (`stream_shared_vm`).
    pub(crate) stream: Option<crate::modules::stream_shared_vm::Intrinsics>,
}

/// The guest `process`: its module, signals, IPC channel and exception capture.
#[derive(Default)]
pub(crate) struct Process {
    pub(crate) module: Option<quench_runtime::RootId>,
    pub(crate) capture_state: Option<quench_runtime::RootId>,
    pub(crate) signals: crate::modules::process_signals_state::SignalState,
    pub(crate) ipc: crate::modules::child_process_ipc_shared_vm::State,
}

/// The process's options: its command line's, its report's, and the environment's at startup.
pub(crate) struct Config {
    pub(crate) cli: crate::modules::cli_options::CliOptions,
    pub(crate) report: crate::modules::report_configuration_shared_vm::State,
    /// `NODE_OPTIONS` as the process started with it.
    node_options: Option<String>,
    /// Whether `NODE_PENDING_DEPRECATION=1` was set at startup.
    pending_deprecation: bool,
}

impl Config {
    fn from_environment() -> Self {
        Self {
            cli: Default::default(),
            report: Default::default(),
            node_options: node_options(),
            pending_deprecation: std::env::var("NODE_PENDING_DEPRECATION").as_deref() == Ok("1"),
        }
    }
}

/// The `net` module's sockets, servers, handle roots and auto-select-family options.
pub(crate) struct Net {
    pub(crate) auto_select_family_attempt_timeout: u64,
    pub(crate) auto_select_family: bool,
    pub(crate) sockets: std::collections::HashMap<u64, NetSocket>,
    pub(crate) closing_sockets: std::collections::HashMap<u64, quench_runtime::RootId>,
    pub(crate) socket_close_completed: Option<quench_runtime::RootId>,
    pub(crate) servers: std::collections::HashMap<u64, NetServer>,
    pub(crate) socket_constructor: Option<quench_runtime::RootId>,
    pub(crate) handle_owner_symbol: Option<quench_runtime::RootId>,
    pub(crate) server_on_connection: Option<quench_runtime::RootId>,
    pub(crate) handle_onclose_symbol: Option<quench_runtime::RootId>,
    pub(crate) socket_option_keys: Option<quench_runtime::RootId>,
    pub(crate) handle_identities: Vec<(quench_runtime::HostWeakRoot, u64)>,
    pub(crate) handle_close_callbacks: std::collections::HashMap<u64, quench_runtime::RootId>,
}

impl Default for Net {
    fn default() -> Self {
        Self {
            auto_select_family_attempt_timeout:
                crate::modules::net_config::DEFAULT_AUTO_SELECT_FAMILY_ATTEMPT_TIMEOUT,
            auto_select_family: crate::modules::net_config::DEFAULT_AUTO_SELECT_FAMILY,
            sockets: Default::default(),
            closing_sockets: Default::default(),
            socket_close_completed: None,
            servers: Default::default(),
            socket_constructor: None,
            handle_owner_symbol: None,
            server_on_connection: None,
            handle_onclose_symbol: None,
            socket_option_keys: None,
            handle_identities: Vec::new(),
            handle_close_callbacks: Default::default(),
        }
    }
}

impl SharedNodeState {
    /// Records `epoch` as pruned; `false` when the tables were already pruned at it.
    pub(crate) fn mark_collected_pruned(&mut self, epoch: u64) -> bool {
        if self.collected_pruned_epoch == Some(epoch) {
            return false;
        }
        self.collected_pruned_epoch = Some(epoch);
        true
    }

    fn new(
        fs: crate::modules::fs_state::FsState,
        cwd: crate::modules::process_state::ProcessCwd,
        process_argv: crate::modules::process_state::ProcessArgs,
        process_control: crate::modules::process_state::ProcessControl,
        async_identity: crate::modules::async_hooks_state::AsyncIdentity,
    ) -> Self {
        use crate::modules::async_hooks_state::SharedAsyncHooksState;
        Self {
            vm_scripts: Default::default(),
            async_hooks: SharedAsyncHooksState::new(async_identity),
            native: Default::default(),
            dns: Default::default(),
            scheduler: crate::modules::shared_event_loop::SharedEventLoop::new(),
            fs,
            fs_watch: Default::default(),
            tls_contexts: Armed::default(),
            sqlite: LazyState::default(),
            #[cfg(quench_icu)]
            icu_converters: Default::default(),
            fs_classes: Default::default(),
            fs_stat_watch: Default::default(),
            cwd,
            builtin_cache: Default::default(),
            buffer_pool: Default::default(),
            commonjs_cache: None,
            module_parent_api: None,
            active_esm_requires: Default::default(),
            module_require_trace_active: false,
            event_targets_api: None,
            node_error_api: None,
            intrinsics: Default::default(),
            trace: Default::default(),
            process_argv,
            process_control,
            process: Default::default(),
            stdin: Default::default(),
            node_test: Default::default(),
            cluster: Default::default(),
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
            messaging: Default::default(),
            dns_channels: Default::default(),
            serdes: Default::default(),
            unhandled_rejection_mode: crate::modules::process_state::UnhandledRejectionMode::Throw,
            output: None,
            stdout_output: None,
            path_module: None,
            timer_handle_api: None,
            tick_invocation: None,
            collected_pruned_epoch: None,
            error_event_name: None,
            stream_high_water_marks: Default::default(),
            emitter_keys: None,
            timer_duration_warnings: Default::default(),
            exec_argv: Vec::new(),
            config: Config::from_environment(),
            diagnostics: Default::default(),
            http: crate::modules::http_shared_vm::State::new(),
            http2: crate::modules::http2_shared_vm::State::new(),
            tcp: crate::modules::net_shared_vm::Transport::new(),
            net: Default::default(),
            udp: Default::default(),
            child_process_shell_args_warning_emitted: false,
            child_processes: std::collections::HashMap::new(),
            poll_sources: [None; POLL_SLOTS],
        }
    }
}

impl NodeHost {
    #[cfg(feature = "native-execution")]
    pub(crate) fn accepts_native_bootstrap(&self) -> bool {
        let state = self.shared_state.borrow();
        state.exec_argv.is_empty()
            && state.config.node_options.is_none()
            && !state.config.pending_deprecation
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
