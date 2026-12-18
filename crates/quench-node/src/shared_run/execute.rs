//! Runs one entry on its shared-VM host: starts its runtime, executes its program,
//! and finishes it through Node's job, exit and error lifecycle.

use super::entry::{EntryPoint, entry_point};
use super::*;
use std::cell::RefCell;

/// What every runtime of one entry boots its host from: the process's arguments and
/// capabilities, and the entry's flags and file.
struct HostSeed {
    argv: Vec<String>,
    capabilities: crate::host::HostCapabilities,
    exec_argv: Vec<String>,
    input: crate::host::node_host::InputKind,
    eval_print: Option<String>,
    commonjs_entry: Option<PathBuf>,
    entry_goal: EntryGoal,
    entry_file: Option<PathBuf>,
}

impl HostSeed {
    fn scalar_realm_facts(
        &self,
        no_worker: bool,
    ) -> crate::host::node_host::scalar::ScalarRealmFacts {
        let scalar_console = crate::host::shared_vm::operation!("scalarConsoleLog").0 as usize;
        let no_hmr = !crate::host::hmr::requested(&self.exec_argv);
        crate::host::node_host::scalar::ScalarRealmFacts {
            plain_file: matches!(self.input, crate::host::node_host::InputKind::File),
            no_commonjs_entry: self.commonjs_entry.is_none(),
            no_eval_print: self.eval_print.is_none(),
            not_building_snapshot: true,
            not_bootstrapped: true,
            scalar_console_available: self
                .capabilities
                .operations
                .get(scalar_console)
                .is_some_and(Option::is_some),
            exec_argv_empty: self.exec_argv.is_empty(),
            node_options_absent: crate::host::node_host::node_options().is_none(),
            no_pending_deprecation: std::env::var("NODE_PENDING_DEPRECATION").as_deref()
                != Ok("1"),
            no_hmr,
            no_worker,
            no_polls: no_worker && no_hmr,
        }
    }
}

/// An entry ready to run: its source, the name and kind it compiles under, and its host seed.
struct PreparedEntry {
    seed: HostSeed,
    source: String,
    name: String,
    kind: SourceKind,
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
    capabilities: crate::host::HostCapabilities,
) -> Result<ImageExit, String> {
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
    boot.run(worker, teardown)
}

/// What the entry's input tells its host.
fn input_kind(input: &SharedInput) -> crate::host::node_host::InputKind {
    use crate::host::node_host::InputKind;
    match input {
        SharedInput::Stdin { .. } => InputKind::Stdin,
        SharedInput::File { .. } => InputKind::File,
        SharedInput::Eval { source, goal, .. } => InputKind::Eval {
            nonempty: !source.is_empty(),
            crypto: matches!(goal, EntryGoal::Node | EntryGoal::CommonJs)
                && crate::modules::eval_globals_shared_vm::binds_crypto(source),
        },
    }
}

/// Reads the entry `input` names, and the flags its host takes from that entry.
fn prepare_entry(
    input: SharedInput,
    argv: Vec<String>,
    capabilities: crate::host::HostCapabilities,
) -> Result<PreparedEntry, String> {
    let entry_input = input_kind(&input);
    enable_loading_frontends();
    let (entry, eval_print) = entry_point(input, entry_input.inline_source())?;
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
        input: entry_input,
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
    host.input = seed.input;
    host.eval_print.clone_from(&seed.eval_print);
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
    shared_state.borrow_mut().modules.messaging.context = worker;
    let mut state = shared_state.borrow_mut();
    let argv = state.process_argv.clone();
    let exec_argv = state.exec_argv.clone();
    state
        .modules
        .trace
        .open_environment(argv.as_slice(), &exec_argv);
    drop(state);
    Ok(host)
}

/// Installs the hot-replacement state and poll of the entry's file on its host.
fn enable_hot_replacement(shared_state: &RefCell<crate::host::SharedNodeState>, seed: &HostSeed) {
    if let Some(entry) = &seed.entry_file {
        let mut state = shared_state.borrow_mut();
        state.loader.hmr = Some(crate::host::hmr::HmrState::new(entry.clone()));
        state.poll_on(
            crate::host::node_host::PollSlot::Hmr,
            |runtime, program, _| crate::host::hmr::poll(runtime, program),
        );
    }
}

impl Boot<'_> {
    fn run(
        &self,
        worker: Option<crate::modules::worker_shared_vm::WorkerContext>,
        teardown: Teardown,
    ) -> Result<ImageExit, String> {
        if matches!(teardown, Teardown::ProcessExit) && worker.is_none() {
            if let Some(permit) =
                NodeHost::scalar_cli_permit(self.seed.scalar_realm_facts(true))
            {
                return self.run_scalar_candidate(teardown, permit);
            }
        }
        let host = entry_host(self.seed, worker)?;
        EntryRuntime::with_projected_entry(
            host,
            self.mode,
            self.memory_policy,
            teardown,
            |host| {
                let program = quench_runtime::Engine::compile_entry(self.request)
                    .map_err(|error| format!("{error:?}"))?;
                let shared_state = host.shared_state();
                if let Some(worker) = &shared_state.borrow().modules.messaging.context {
                    worker.control.set_online();
                }
                Ok(program)
            },
            finish_shared_execution,
            |host| host.permits_scalar_realm().then_some(NodeHost::initialize_scalar),
        )
    }

    fn run_scalar_candidate(
        &self,
        teardown: Teardown,
        permit: crate::host::node_host::scalar::ScalarRealmPermit,
    ) -> Result<ImageExit, String> {
        let program = std::rc::Rc::new(
            quench_runtime::Engine::compile_entry(self.request)
                .map_err(|error| format!("{error:?}"))?,
        );
        let prepared = EntryRuntime::prepare_entry(program);
        let mut scalar_host =
            crate::host::node_host::NodeScalarHost::from_cli_args(&self.seed.argv, permit);
        match EntryRuntime::try_run_closed_scalar(prepared, &mut scalar_host) {
            quench_runtime::ClosedScalarAttempt::Completed(result) => result
                .map(|_| ImageExit::Completed)
                .map_err(|error| match error {}),
            quench_runtime::ClosedScalarAttempt::Declined(prepared) => {
                let host = entry_host(self.seed, None)?;
                EntryRuntime::run_prepared_projected_entry(
                    host,
                    prepared,
                    self.mode,
                    self.memory_policy,
                    teardown,
                    finish_shared_execution,
                    |host| host.permits_scalar_realm().then_some(NodeHost::initialize_scalar),
                )
            }
        }
    }
}

/// Shared Node job/exit/error lifecycle for source and native entry publication.
pub fn finish_shared_execution(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    execution: Result<(), quench_runtime::JsError>,
) -> Result<ImageExit, String> {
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
            return Ok(ImageExit::GuestExit { code });
        }
        return Err(error);
    }
    reporting?;
    if let Some(code) = shared_state.borrow().process_control.exit_code() {
        return Ok(ImageExit::GuestExit { code });
    }
    match runtime
        .module_evaluation_pending(program)
        .map_err(|error| error.to_string())?
    {
        true => Ok(ImageExit::PendingTopLevelAwait),
        false => Ok(ImageExit::Completed),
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
