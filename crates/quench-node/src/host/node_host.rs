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
pub(crate) mod scalar;
mod snapshot;
mod state_groups;
pub(crate) use state_groups::{CachedApis, LoaderState, ModuleStates};

pub use capabilities::{HostCapabilities, HostPoller, HostPollers, unlinked_operation};
pub(crate) use entry::{CommonJsCache, CommonJsEntry, InlineSource, InputKind};
pub(crate) use handles::{
    ChildHandlePhase, ChildProcessEvent, CloseEvent, ExitFact, NetSocket, SharedChildProcess,
};
pub(crate) use poll::{POLL_SLOTS, PollSlot, PollSource};
pub(crate) use scalar::NodeScalarHost;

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
    pub(crate) module_assets: crate::module_assets::ModuleAssetState,
    #[cfg(feature = "native-execution")]
    pub(crate) native_program_resolver: Option<Box<NativeProgramResolver>>,
    /// Whether bootstrap has finished (`Host::initialize`, or `Host::resume` of a native image).
    pub(crate) bootstrapped: bool,
    pub(crate) shared_state: Rc<RefCell<SharedNodeState>>,
    /// The host services this executable links (`with_capabilities`).
    pub(crate) capabilities: HostCapabilities,
    pub(crate) commonjs_entry: Option<CommonJsEntry>,
    /// The entry's input, which decides its inline source and eval facts.
    pub(crate) input: InputKind,
    /// `--print`'s source, which the host evaluates as the entry (`eval_globals_shared_vm::print`).
    pub(crate) eval_print: Option<String>,
    pub(crate) net_pending_writes: Vec<(u64, Vec<u8>, bool)>,
    pub(crate) net_pending_ends: Vec<(u64, bool)>,
    pub(crate) net_pending_destroys: Vec<(u64, bool)>,
    /// Whether this host builds a startup snapshot, ending `initialize` at its point.
    pub building_snapshot: bool,
    /// Builtins a snapshot under construction loads: an AOT image's
    /// snapshot keeps the builtins its program graph names, built at compile time.
    pub snapshot_builtins: Vec<String>,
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
    /// The scalar realm is only sound for a plain file entry with no Node bootstrap options or
    /// lifecycle observers. The bytecode proof separately limits guest-visible effects.
    pub(crate) fn permits_scalar_realm(&self) -> bool {
        self.scalar_realm_permit().is_some()
    }

    pub(crate) fn scalar_realm_permit(&self) -> Option<scalar::ScalarRealmPermit> {
        let scalar_console = crate::host::shared_vm::operation!("scalarConsoleLog").0 as usize;
        let state = self.shared_state.borrow();
        Self::scalar_cli_permit(scalar::ScalarRealmFacts {
            plain_file: matches!(self.input, InputKind::File),
            no_commonjs_entry: self.commonjs_entry.is_none(),
            no_eval_print: self.eval_print.is_none(),
            not_building_snapshot: !self.building_snapshot,
            not_bootstrapped: !self.bootstrapped,
            scalar_console_available: self
                .capabilities
                .operations
                .get(scalar_console)
                .is_some_and(Option::is_some),
            exec_argv_empty: state.exec_argv.is_empty(),
            node_options_absent: state.config.node_options.is_none(),
            no_pending_deprecation: !state.config.pending_deprecation,
            no_hmr: state.loader.hmr.is_none(),
            no_worker: state.modules.messaging.context.is_none(),
            no_polls: state.poll_sources.iter().all(Option::is_none),
        })
    }

    /// Installs only the Node globals admitted by the scalar bytecode proof.
    pub(crate) fn initialize_scalar(
        context: &mut quench_runtime::NativeContext<'_>,
    ) -> Result<(), quench_runtime::RootedError> {
        use crate::host::shared_vm::operation;
        let argv = crate::modules::js::node_state(context)
            .borrow()
            .process_argv
            .clone();
        let values = argv
            .as_slice()
            .iter()
            .map(|value| context.string_rooted(value))
            .collect::<Vec<_>>();
        let argv = context.array_rooted(&values)?;
        let process = context.object_rooted()?;
        let key = context.string_rooted("argv");
        context.define_data_property_rooted(process, key, argv, true, true, true)?;

        let console = context.object_rooted()?;
        let log = context.host_function_named(operation!("scalarConsoleLog"), "log")?;
        let key = context.string_rooted("log");
        context.define_data_property_rooted(console, key, log, true, true, true)?;

        let global = context.global_root()?;
        let key = context.string_rooted("process");
        context.define_data_property_rooted(global, key, process, true, true, true)?;
        let key = context.string_rooted("console");
        context.define_data_property_rooted(global, key, console, true, false, true)?;
        Ok(())
    }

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
            self.modules.tls_contexts.hooks(),
            self.modules.crypto_secret_jobs.hooks(),
            self.modules.crypto_key_material.hooks(),
            #[cfg(quench_openssl_provider)]
            self.modules.crypto_signatures.hooks(),
            #[cfg(quench_openssl_provider)]
            self.modules.crypto_hashes.hooks(),
            #[cfg(quench_openssl_provider)]
            self.modules.crypto.hooks(),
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
    pub(crate) connections: quench_runtime::dense_map::FlatSet<u64>,
    pub(crate) phase: NetServerPhase,
}

/// Host-owned state and lifecycle data for the shared VM path.
pub(crate) struct SharedNodeState {
    /// The per-module states that start empty and fill as the program loads each module.
    pub(crate) modules: ModuleStates,
    /// JS values the host roots once and reuses: module and error APIs, the builtin cache, the event and timer constructors.
    pub(crate) apis: CachedApis,
    /// The module loader's bookkeeping: the CommonJS cache, require tracing, `--hmr` and REPL inputs.
    pub(crate) loader: LoaderState,
    pub(crate) async_hooks: crate::modules::async_hooks_state::SharedAsyncHooksState,
    pub(crate) native: Native,
    pub(crate) scheduler: crate::modules::shared_event_loop::SharedEventLoop,
    pub(crate) fs: crate::modules::fs_state::FsState,
    pub(crate) cwd: crate::modules::process_state::ProcessCwd,
    pub(crate) intrinsics: Intrinsics,
    /// Immutable startup arguments used to build guest process.argv.
    pub(crate) process_argv: crate::modules::process_state::ProcessArgs,
    pub(crate) process_control: crate::modules::process_state::ProcessControl,
    pub(crate) process: Process,
    pub(crate) unhandled_rejection_mode: crate::modules::process_state::UnhandledRejectionMode,
    pub(crate) output: Option<NodeOutputSink>,
    /// Optional stdout-only sink. Worker stdio pipes use this to keep stdout
    /// separate from diagnostic and stderr output.
    pub(crate) stdout_output: Option<NodeOutputSink>,
    /// The collection epoch the collected-resource tables were last pruned at (`None` before the
    /// first prune and after the VM heap is replaced, whose epochs restart).
    pub(crate) collected_pruned_epoch: Option<u64>,
    /// The high water marks `stream.getDefaultHighWaterMark` returns.
    pub(crate) stream_high_water_marks:
        crate::modules::stream_shared_vm::state::DefaultHighWaterMarks,
    pub(crate) timer_duration_warnings: crate::modules::timers_shared_vm::TimerDurationWarnings,
    pub(crate) timer_handles: crate::modules::timers_shared_vm::HandleRefs,
    /// Invocation flags supplied by the embedder for this logical process.
    pub(crate) exec_argv: Vec<String>,
    pub(crate) config: Config,
    pub(crate) http: crate::modules::http_shared_vm::State,
    pub(crate) http2: crate::modules::http2_shared_vm::State,
    /// The socket transport, made only when the program can create a socket.
    pub(crate) tcp: crate::modules::net_shared_vm::Transport,
    pub(crate) net: Net,
    pub(crate) child_process_shell_args_warning_emitted: bool,
    pub(crate) child_processes: crate::handle_table::HandleTable<SharedChildProcess>,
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
    pub(crate) tcp_listeners: crate::handle_table::HandleMap<quench_runtime::RootId>,
    pub(crate) zlib: crate::modules::zlib_native_shared_vm::State,
    /// `fs` reads and stats running on native workers, by poll slot.
    pub(crate) fs_offload: crate::handle_table::HandleTable<crate::modules::fs_shared_vm::offload::Pending>,
}

/// The bootstrap's intrinsics of `node:util` and `node:stream`.
#[derive(Default)]
pub(crate) struct Intrinsics {
    pub(crate) util: Option<crate::modules::util_shared_vm::UtilIntrinsics>,
    /// The `stream` module's symbols, classes and scheduled operations (`stream_shared_vm`).
    pub(crate) stream: Option<crate::modules::stream_shared_vm::Intrinsics>,
    /// The `customPromisifyArgs` symbol util's primordials and `fs` share, made on first need:
    /// `fs` names it without building `util` (`promisify_args_symbol`).
    pub(crate) promisify_args: Option<quench_runtime::RootId>,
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
    pub(crate) sockets: crate::handle_table::HandleMap<NetSocket>,
    pub(crate) closing_sockets: crate::handle_table::HandleMap<quench_runtime::RootId>,
    pub(crate) socket_close_completed: Option<quench_runtime::RootId>,
    pub(crate) servers: crate::handle_table::HandleMap<NetServer>,
    pub(crate) socket_constructor: Option<quench_runtime::RootId>,
    pub(crate) handle_owner_symbol: Option<quench_runtime::RootId>,
    pub(crate) server_on_connection: Option<quench_runtime::RootId>,
    pub(crate) handle_onclose_symbol: Option<quench_runtime::RootId>,
    pub(crate) socket_option_keys: Option<quench_runtime::RootId>,
    pub(crate) handle_identities: Vec<(quench_runtime::HostWeakRoot, u64)>,
    pub(crate) handle_close_callbacks: crate::handle_table::HandleMap<quench_runtime::RootId>,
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
            modules: Default::default(),
            apis: Default::default(),
            loader: Default::default(),
            async_hooks: SharedAsyncHooksState::new(async_identity),
            native: Default::default(),
            scheduler: crate::modules::shared_event_loop::SharedEventLoop::new(),
            fs,
            cwd,
            intrinsics: Default::default(),
            process_argv,
            process_control,
            process: Default::default(),
            unhandled_rejection_mode: crate::modules::process_state::UnhandledRejectionMode::Throw,
            output: None,
            stdout_output: None,
            collected_pruned_epoch: None,
            stream_high_water_marks: Default::default(),
            timer_duration_warnings: Default::default(),
            timer_handles: Default::default(),
            exec_argv: Vec::new(),
            config: Config::from_environment(),
            http: crate::modules::http_shared_vm::State::new(),
            http2: crate::modules::http2_shared_vm::State::new(),
            tcp: crate::modules::net_shared_vm::Transport::new(),
            net: Default::default(),
            child_process_shell_args_warning_emitted: false,
            child_processes: crate::handle_table::HandleTable::new(),
            poll_sources: [None; POLL_SLOTS],
        }
    }
}

impl NodeHost {
    #[cfg(feature = "native-execution")]
    pub fn accepts_native_bootstrap(&self) -> bool {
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
        create_test_runner_tmp_parent();
        let shared = startup_shared_state(argv);
        Self {
            capabilities,
            #[cfg(feature = "native-execution")]
            module_assets: Default::default(),
            #[cfg(feature = "native-execution")]
            native_program_resolver: None,
            bootstrapped: false,
            shared_state: Rc::new(RefCell::new(shared)),
            commonjs_entry: None,
            input: InputKind::default(),
            eval_print: None,
            resolved_imports: Default::default(),
            esm_required: Default::default(),
            net_pending_writes: Vec::new(),
            net_pending_ends: Vec::new(),
            net_pending_destroys: Vec::new(),
            building_snapshot: false,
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
    let process_control = crate::modules::process_state::ProcessControl::new();
    let cwd = crate::modules::process_state::ProcessCwd::from_current_directory();
    SharedNodeState::new(fs, cwd, argv, process_control, async_identity)
}

mod reset;

#[cfg(test)]
mod tests;
