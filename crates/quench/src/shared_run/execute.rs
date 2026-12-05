//! Runs one entry on its shared-VM host: starts or restores its runtime, executes its program,
//! and finishes it through Node's job, exit and error lifecycle.

use super::entry::{EntryPoint, entry_point};
use super::*;
use std::cell::RefCell;

/// What the entry's input tells its host: whether it is an eval with source, whether it binds
/// `crypto`, and where its inline source comes from.
struct InputFlags {
    eval_builtin_globals: bool,
    eval_source_nonempty: bool,
    eval_crypto: bool,
    inline_source: crate::host::node_host::InlineSource,
}

/// What every runtime of one entry boots its host from: the process's arguments and
/// capabilities, and the entry's flags and file.
struct HostSeed {
    argv: Vec<String>,
    capabilities: crate::host::HostCapabilities,
    exec_argv: Vec<String>,
    flags: InputFlags,
    eval_print: Option<String>,
    commonjs_entry: Option<PathBuf>,
    entry_goal: EntryGoal,
    entry_file: Option<PathBuf>,
}

/// An entry ready to run: its source, the name and kind it compiles under, and its host seed.
struct PreparedEntry {
    seed: HostSeed,
    source: String,
    name: String,
    kind: SourceKind,
}

/// How a run's program begins: resuming a saved wait, running restored state, or running the
/// deferred jobs of a freshly compiled program.
enum Entering {
    Resume,
    Restored,
    Fresh,
}

/// The startup state a run begins from: the saved wait it resumes, or the startup snapshot
/// that restores its entry.
struct Startup {
    resuming: bool,
    snapshot: Option<quench_runtime::KeptBytes>,
    snapshot_path: Option<PathBuf>,
}

/// The settings every runtime of one entry boots with.
struct Boot<'a> {
    seed: &'a HostSeed,
    request: ExecutionRequest<'a>,
    mode: quench_runtime::ExecutionMode,
    memory_policy: MemoryPolicy,
}

pub(super) fn execute_shared_on_worker(
    input: SharedInput,
    argv: Vec<String>,
    worker: Option<crate::modules::worker_shared_vm::WorkerContext>,
    mode: quench_runtime::ExecutionMode,
    teardown: Teardown,
    rest: Option<Vec<u8>>,
    capabilities: crate::host::HostCapabilities,
) -> Result<SharedCompletion, String> {
    let PreparedEntry {
        seed,
        source,
        name,
        kind,
    } = prepare_entry(input, argv, capabilities)?;
    let _guest_call_limit =
        guest_call_limit(&seed.exec_argv).map(quench_stack::GuestCallLimitGuard::enter);
    let boot = Boot {
        seed: &seed,
        request: ExecutionRequest {
            source: &source,
            name: &name,
            kind,
        },
        mode,
        memory_policy: select_memory_policy(),
    };
    let (mut runtime, program, entering) = boot.start(worker, rest, teardown)?;
    let shared_state = runtime.host_mut().shared_state();
    if let Some(worker) = &shared_state.borrow().messaging.context {
        worker.control.set_online();
    }
    let execution = match entering {
        Entering::Resume => runtime.resume_restored(),
        Entering::Restored => runtime.execute_restored(&program),
        Entering::Fresh => runtime.execute_deferred_jobs(&program),
    };
    finish_shared_execution(&mut runtime, &program, execution)
}

/// What the entry's input tells its host.
fn input_flags(input: &SharedInput) -> InputFlags {
    InputFlags {
        eval_builtin_globals: matches!(input, SharedInput::Eval { .. }),
        eval_source_nonempty: matches!(input, SharedInput::Eval { source, .. } if !source.is_empty()),
        eval_crypto: matches!(
            input,
            SharedInput::Eval {
                source,
                goal: EntryGoal::Node | EntryGoal::CommonJs,
                ..
            } if crate::modules::eval_globals_shared_vm::binds_crypto(source)
        ),
        inline_source: match input {
            SharedInput::Stdin { .. } => crate::host::node_host::InlineSource::Stdin,
            _ => crate::host::node_host::InlineSource::Eval,
        },
    }
}

/// Reads the entry `input` names, and the flags its host takes from that entry.
fn prepare_entry(
    input: SharedInput,
    argv: Vec<String>,
    capabilities: crate::host::HostCapabilities,
) -> Result<PreparedEntry, String> {
    let flags = input_flags(&input);
    enable_loading_frontends();
    let (entry, eval_print) = entry_point(input, flags.inline_source)?;
    let EntryPoint {
        source,
        name,
        kind,
        commonjs_entry,
        exec_argv,
        goal: entry_goal,
        file: entry_file,
    } = entry;
    let seed = HostSeed {
        argv,
        capabilities,
        exec_argv,
        flags,
        eval_print,
        commonjs_entry,
        entry_goal,
        entry_file,
    };
    Ok(PreparedEntry {
        seed,
        source,
        name,
        kind,
    })
}

/// The host one runtime of the entry runs on, attached to the worker that runs it (or none).
fn entry_host(
    seed: &HostSeed,
    worker: Option<crate::modules::worker_shared_vm::WorkerContext>,
) -> Result<NodeHost, String> {
    let mut host = NodeHost::with_capabilities(seed.argv.clone(), seed.capabilities)
        .with_exec_argv(seed.exec_argv.clone())?;
    host.inline_source = seed.flags.inline_source;
    host.eval_builtin_globals = seed.flags.eval_builtin_globals;
    host.eval_source_nonempty = seed.flags.eval_source_nonempty;
    host.eval_print.clone_from(&seed.eval_print);
    host.eval_crypto = seed.flags.eval_crypto;
    let host = match seed.commonjs_entry.clone() {
        Some(path) => host.with_commonjs_entry_goal(path, seed.entry_goal),
        None => host,
    };
    let shared_state = host.shared_state();
    // Workers' modules are not hot-replaced: their edits restart nothing.
    if worker.is_none() && crate::host::hmr::requested(&seed.exec_argv) {
        enable_hot_replacement(&shared_state, seed);
    }
    if worker.is_some() {
        shared_state.borrow_mut().poll_on(
            crate::host::node_host::PollSlot::Worker,
            crate::modules::worker_shared_vm::poll,
        );
    }
    shared_state.borrow_mut().messaging.context = worker;
    let mut state = shared_state.borrow_mut();
    let argv = state.process_argv.clone();
    let exec_argv = state.exec_argv.clone();
    state.trace.open_environment(argv.as_slice(), &exec_argv);
    drop(state);
    Ok(host)
}

/// Installs the hot-replacement state and poll of the entry's file on its host.
fn enable_hot_replacement(shared_state: &RefCell<crate::host::SharedNodeState>, seed: &HostSeed) {
    if let Some(entry) = &seed.entry_file {
        let mut state = shared_state.borrow_mut();
        state.hmr = Some(crate::host::hmr::HmrState::new(entry.clone()));
        state.poll_on(
            crate::host::node_host::PollSlot::Hmr,
            |runtime, program, _| crate::host::hmr::poll(runtime, program),
        );
    }
}

/// The startup state of a run, and the startup image its runtime maps when no snapshot serves it.
fn startup_state(
    host: &NodeHost,
    seed: &HostSeed,
    source: &str,
    rest: Option<Vec<u8>>,
    in_worker: bool,
    teardown: Teardown,
) -> (Startup, Option<Box<EntryRuntime>>) {
    let snapshot_entry = match &seed.entry_file {
        Some(path) => Some(crate::host::startup_snapshot::SnapshotEntry::File(path)),
        None if seed.flags.eval_builtin_globals => {
            Some(crate::host::startup_snapshot::SnapshotEntry::Inline(source))
        }
        None => None,
    };
    let resuming = rest.is_some();
    let (snapshot_path, image_path) =
        crate::host::startup_snapshot::startup_paths(host, snapshot_entry, in_worker);
    let snapshot_path = snapshot_path.filter(|_| !resuming);
    let snapshot = match rest {
        Some(rest) => Some(std::rc::Rc::new(rest) as quench_runtime::KeptBytes),
        None => snapshot_path
            .as_deref()
            .and_then(crate::host::startup_snapshot::load_or_schedule),
    };
    // A file entry no snapshot serves maps the runtime its startup image holds, if any.
    let image = image_path
        .filter(|_| snapshot.is_none() && !resuming)
        .and_then(|path| crate::host::startup_image::adopt(&path, teardown));
    (
        Startup {
            resuming,
            snapshot,
            snapshot_path,
        },
        image,
    )
}

/// The runtime an entry boots: its startup image's, adopting the host, or a fresh one over it.
fn boot_runtime(
    host: NodeHost,
    image: Option<Box<EntryRuntime>>,
    teardown: Teardown,
) -> Box<EntryRuntime> {
    match image {
        Some(mut runtime) => {
            runtime.host_mut().adopt_process(host);
            runtime
        }
        None => Box::new(EntryRuntime::new(Runtime::new(host), teardown)),
    }
}

impl Boot<'_> {
    /// Boots the entry: its host, startup state and runtime, then the program that runs in it.
    fn start(
        &self,
        worker: Option<crate::modules::worker_shared_vm::WorkerContext>,
        rest: Option<Vec<u8>>,
        teardown: Teardown,
    ) -> Result<(Box<EntryRuntime>, quench_runtime::ResidualProgram, Entering), String> {
        let in_worker = worker.is_some();
        let host = entry_host(self.seed, worker)?;
        #[cfg(feature = "profile-memory")]
        profile_startup_boundary("node_host_ready");
        let (startup, image) = startup_state(
            &host,
            self.seed,
            self.request.source,
            rest,
            in_worker,
            teardown,
        );
        let adopted = image.is_some();
        let resuming = startup.resuming;
        let mut runtime = self.configured_runtime(host, image, teardown);
        let program = self.compile(&mut runtime)?;
        #[cfg(feature = "profile-memory")]
        profile_startup_boundary("node_entry_compiled");
        // A mapped runtime's entry compiled from source leaves the parser's and compiler's pages, as
        // the module loader's entry does (`commonjs`); one the cache served keeps its hold, and this
        // releases nothing (`resident_pages::end_adopted_hold`).
        if adopted {
            crate::host::resident_pages::release_after_entry_compile();
        }
        let (program, restored) = self.restore(&mut runtime, startup, program, adopted)?;
        let entering = match (resuming, restored) {
            (true, _) => Entering::Resume,
            (false, true) => Entering::Restored,
            (false, false) => Entering::Fresh,
        };
        Ok((runtime, program, entering))
    }

    /// The runtime an entry boots, configured for this run.
    fn configured_runtime(
        &self,
        host: NodeHost,
        image: Option<Box<EntryRuntime>>,
        teardown: Teardown,
    ) -> Box<EntryRuntime> {
        // Start-up runs no compilation boundary before the bootstrap's first module: the host's
        // and the realm's set-up code leave here (`resident_pages::release_at_module_load`).
        crate::host::resident_pages::release_read_only_pages();
        let mut runtime = boot_runtime(host, image, teardown);
        self.configure(&mut runtime);
        #[cfg(feature = "profile-memory")]
        profile_startup_boundary("node_vm_allocated");
        crate::host::resident_pages::release_read_only_pages();
        runtime
    }

    fn configure(&self, runtime: &mut EntryRuntime) {
        runtime.set_execution_mode(self.mode);
        runtime.set_memory_policy(self.memory_policy);
        crate::qimg::install(runtime);
    }

    fn compile(
        &self,
        runtime: &mut EntryRuntime,
    ) -> Result<quench_runtime::ResidualProgram, String> {
        runtime
            .compile_entry(self.request)
            .map_err(|error| format!("{error:?}"))
    }

    /// Restores the entry's state into its runtime: the adopted image's main, then the
    /// snapshot. A snapshot that fails to restore is replaced by a fresh compile. Returns the
    /// program to run, and whether restored state runs it.
    fn restore(
        &self,
        runtime: &mut EntryRuntime,
        startup: Startup,
        mut program: quench_runtime::ResidualProgram,
        adopted: bool,
    ) -> Result<(quench_runtime::ResidualProgram, bool), String> {
        let mut restored = false;
        if adopted {
            program = runtime.adopt_main(&program)?;
            restored = true;
        }
        let Some(snapshot) = startup.snapshot else {
            return Ok((program, restored));
        };
        let path = startup.snapshot_path.as_deref();
        match runtime.restore_snapshot(snapshot, &program, |host, reader| {
            host.read_snapshot(reader)
        }) {
            Ok(entry) => {
                crate::host::startup_snapshot::report(path, Ok(()));
                Ok((entry, true))
            }
            Err(error) if startup.resuming => {
                Err(format!("resuming the saved wait for input: {error}"))
            }
            Err(error) => {
                crate::host::startup_snapshot::report(path, Err(&error));
                // The restore may have left the runtime half replaced: boot a fresh one.
                **runtime = Runtime::new(entry_host(self.seed, None)?);
                self.configure(runtime);
                Ok((self.compile(runtime)?, restored))
            }
        }
    }
}

/// Shared Node job/exit/error lifecycle for source and native entry publication.
pub(crate) fn finish_shared_execution(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    execution: Result<(), quench_runtime::JsError>,
) -> Result<SharedCompletion, String> {
    // Completion may run jobs and revive guest work; those paths refault as
    // needed instead of retaining the entire initial execution working set.
    crate::host::resident_pages::release_main_text_at_phase_boundary();
    let shared_state = runtime.host_mut().shared_state();
    let completion = settle_execution(runtime, program, &shared_state, execution);
    let reporting = deferred_reporting(runtime, program, &shared_state);
    if let Err(error) = completion {
        // A fatal exception sets status 1 before emitting exit. The guest's
        // exit listeners may replace that status; retain the fatal diagnostic
        // while honoring the final status at the CLI/embedding boundary.
        let code = shared_state.borrow().process_control.exit_code();
        if let Some(code) = code.filter(|code| *code != 1) {
            eprintln!("{error}");
            return Ok(SharedCompletion::GuestExit { code });
        }
        return Err(error);
    }
    reporting?;
    // Teardown's drops run code the program never touched; the run's code pages are no
    // longer needed, so only teardown's own become resident beside its memory.
    crate::host::resident_pages::release_read_only_pages_at_boundary();
    if let Some(code) = shared_state.borrow().process_control.exit_code() {
        return Ok(SharedCompletion::GuestExit { code });
    }
    match runtime
        .module_evaluation_pending(program)
        .map_err(|error| error.to_string())?
    {
        true => Ok(SharedCompletion::PendingTopLevelAwait),
        false => Ok(SharedCompletion::Completed),
    }
}

/// Whether the run already asked to exit with a status.
fn exit_requested(shared_state: &RefCell<crate::host::SharedNodeState>) -> bool {
    shared_state
        .borrow()
        .process_control
        .requested_exit_code()
        .is_some()
}

/// The outcome of an execution: finished, exited on request, or ended by an error.
fn settle_execution(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &RefCell<crate::host::SharedNodeState>,
    execution: Result<(), quench_runtime::JsError>,
) -> Result<(), String> {
    match execution {
        Ok(()) => crate::modules::process_shared_vm::finish_execution(runtime, program),
        Err(_) if exit_requested(shared_state) => {
            crate::modules::process_shared_vm::finish_requested_exit(runtime, program)
        }
        Err(error) => uncaught_outcome(runtime, program, error),
    }
}

/// The outcome of an uncaught error: the exit its handlers take, or the failure it reports.
fn uncaught_outcome(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    error: quench_runtime::JsError,
) -> Result<(), String> {
    let exception = error.thrown_value().map(|value| runtime.root(value));
    let mut failure = quench_runtime::RootedError { error, exception };
    let exit = crate::modules::process_shared_vm::finish_after_uncaught_error(
        runtime,
        program,
        &failure.error,
    );
    let outcome = match exit {
        Ok(true) => Ok(()),
        Ok(false) => Err(crate::modules::process_shared_vm::format_uncaught_error(
            runtime,
            program,
            &mut failure,
        )),
        Err(exit_error) => Err(exit_error),
    };
    if let Some(exception) = exception {
        runtime.release_root(exception);
    }
    outcome
}

/// The deferred execution's report, unless the run already asked to exit.
fn deferred_reporting(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &RefCell<crate::host::SharedNodeState>,
) -> Result<(), String> {
    if exit_requested(shared_state) {
        return Ok(());
    }
    runtime
        .finish_deferred_execution(program)
        .map_err(|error| error.to_string())
}
