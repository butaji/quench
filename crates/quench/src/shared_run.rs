//! Shared-VM entry execution used by the development CLI and inventory worker.

use crate::host::shared_vm::typescript_files::TypeScriptFile;
use crate::host::NodeHost;
use quench_runtime::{ExecutionRequest, MemoryPolicy, Runtime, SourceKind};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

mod bench;
use bench::validate_bench_cli_args;
mod cli;
mod cli_args;
mod cli_help;
mod cli_scan;
mod entry;
mod execute;
pub use cli::run_shared_cli;
use cli_args::{cli_executable_name, cli_option_value, cli_usage_error};
use execute::execute_shared_on_worker;
pub(crate) use execute::finish_shared_execution;

/// Observe startup before a VM exists, using the same opt-in allocator/code census
/// as the runtime's later initialization boundaries.
#[cfg(feature = "profile-memory")]
pub(crate) fn profile_startup_boundary(phase: &str) {
    if quench_runtime::trace::Channel::Memory.on() {
        quench_runtime::report_allocator_memory(phase);
    }
}

/// Initialize signal policy only at an executable's process boundary. Embedders
/// using execute_shared retain ownership of their inherited signal dispositions.
#[cfg(target_os = "linux")]
pub fn initialize_cli_process_signals() -> std::io::Result<()> {
    crate::modules::process_signals_state::reset_cli_dispositions()
}

const TYPESCRIPT_MODULE_ENTRY_NAME: &str = "<quench:typescript-module-entry>";
/// Select the child process's raw stdout/stderr boundary for Quench workers.
pub const CHILD_RUNNER_ENV: &str = "QUENCH_CHILD_RUNNER";

/// The options that name the inline source (`-e`, `-p` and their combined forms), each
/// followed by the source; a print option followed by another option is a switch instead.
/// The status a run exits with when its command line, startup environment or `NODE_OPTIONS` is refused.
const STARTUP_FAILURE_STATUS: u8 = 9;
const INLINE_SOURCE_OPTIONS: &[&str] = &["-e", "--eval", "-pe", "-ep", "-p", "--print"];
const PRINT_SWITCHES: &[&str] = &["-p", "--print"];
/// The forms that carry the inline source after an equals sign.
const INLINE_SOURCE_ASSIGNMENTS: &[&str] = &["--eval=", "--print="];

/// Whether `exec_argv` holds only the inline source's options and their sources, as the CLI
/// records them (none at all included): the bootstrap reads no other option.
pub(crate) fn names_only_inline_source(exec_argv: &[String]) -> bool {
    let mut entries = exec_argv.iter().peekable();
    while let Some(entry) = entries.next() {
        if INLINE_SOURCE_ASSIGNMENTS
            .iter()
            .any(|form| entry.starts_with(form))
        {
            continue;
        }
        if !INLINE_SOURCE_OPTIONS.contains(&entry.as_str()) {
            return false;
        }
        let switch = PRINT_SWITCHES.contains(&entry.as_str())
            && entries.peek().is_none_or(|next| next.starts_with('-'));
        if !switch {
            entries.next();
        }
    }
    true
}

/// The process's memory policy. Every runtime the process starts (its entry's, a restore's
/// replacement, its Workers') uses it: the pages a policy returns at collections
/// (`resident_pages`) are the process's, not one runtime's. The first selection holds.
static PROCESS_MEMORY_POLICY: std::sync::OnceLock<MemoryPolicy> = std::sync::OnceLock::new();

/// The policy this process selected, once `select_memory_policy` has run.
#[cfg_attr(
    not(all(target_os = "linux", target_arch = "x86_64")),
    allow(dead_code)
)]
pub(crate) fn process_memory_policy() -> Option<MemoryPolicy> {
    PROCESS_MEMORY_POLICY.get().copied()
}

/// Selects the process's memory policy once: the default, or memory-first under the
/// `QUENCH_DEV=memory-first` experiment, which child processes inherit with the environment.
pub(crate) fn select_memory_policy() -> MemoryPolicy {
    *PROCESS_MEMORY_POLICY.get_or_init(|| {
        let policy = if quench_runtime::trace::Dev::MemoryFirst.on() {
            MemoryPolicy::MemoryFirst
        } else {
            MemoryPolicy::default()
        };
        crate::allocator_policy::apply(policy);
        policy
    })
}

/// Convert V8's `--stack_size` (in KiB) into a corresponding guest call
/// budget. The VM runs on a larger Rust worker stack, so without this virtual
/// limit a small V8 stack request can overflow Rust before Quench raises the
/// guest `RangeError`. Keep the default stack budget unchanged.
fn guest_call_limit(exec_argv: &[String]) -> Option<usize> {
    let mut requested_kb = None;
    let mut arguments = exec_argv.iter();
    while let Some(argument) = arguments.next() {
        let value = argument
            .strip_prefix("--stack_size=")
            .or_else(|| argument.strip_prefix("--stack-size="))
            .or_else(|| {
                matches!(argument.as_str(), "--stack_size" | "--stack-size")
                    .then(|| arguments.next().map(String::as_str))
                    .flatten()
            });
        if let Some(value) = value.and_then(|value| value.parse::<usize>().ok()) {
            requested_kb = Some(value);
        }
    }
    requested_kb.map(|stack_kb| {
        // A larger stack than the default admits proportionally deeper recursion, as V8's does.
        if stack_kb >= quench_stack::DEFAULT_GUEST_STACK_SIZE_KB {
            return (stack_kb.saturating_mul(quench_stack::DEFAULT_GUEST_CALL_DEPTH)
                / quench_stack::DEFAULT_GUEST_STACK_SIZE_KB)
                .min(quench_stack::MAX_GUEST_CALL_DEPTH);
        }
        let scaled = stack_kb.saturating_mul(quench_stack::DEFAULT_GUEST_CALL_DEPTH)
            / quench_stack::DEFAULT_GUEST_STACK_SIZE_KB
            / 16;
        // Preserve enough frames for the host's normal builtin startup while
        // retaining a substantial reduction for deliberately small stacks.
        // The divisor accounts for Quench's recursive Rust dispatch frames,
        // which are much larger than V8's per-call stack records.
        scaled.clamp(128, quench_stack::DEFAULT_GUEST_CALL_DEPTH)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryGoal {
    Node,
    CommonJs,
    Module,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedCompletion {
    Completed,
    PendingTopLevelAwait,
    GuestExit { code: i32 },
}

impl SharedCompletion {
    /// Process status shared by source and native executable entry points.
    pub fn exit_code(self) -> ExitCode {
        ExitCode::from(self.exit_status())
    }

    /// The process's exit status (`exit_code`).
    pub fn exit_status(self) -> u8 {
        match self {
            Self::Completed => 0,
            Self::PendingTopLevelAwait => quench_runtime::UNSETTLED_TOP_LEVEL_AWAIT_EXIT,
            Self::GuestExit { code } => u8::try_from(code).unwrap_or(1),
        }
    }
}

/// One source form accepted by the shared Node execution path.
pub enum SharedInput {
    Eval {
        source: String,
        goal: EntryGoal,
        exec_argv: Vec<String>,
        print: bool,
    },
    Stdin {
        source: String,
        goal: EntryGoal,
        exec_argv: Vec<String>,
    },
    File {
        path: PathBuf,
        exec_argv: Vec<String>,
        goal: EntryGoal,
    },
}

/// The mode an entry runs in unless told otherwise: native tiers on. `--no-jit` selects the
/// interpreter alone.
const DEFAULT_MODE: quench_runtime::ExecutionMode = quench_runtime::ExecutionMode::Compiled;

/// Execute one entry through the shared VM and the canonical `NodeHost`, in the default
/// mode (`DEFAULT_MODE`).
pub fn execute_shared(input: SharedInput, argv: Vec<String>) -> Result<SharedCompletion, String> {
    execute_shared_with_execution_mode(input, argv, DEFAULT_MODE)
}

/// Execute through the shared VM with the selected interpreter/JIT tier mode.
/// The mode belongs to this Runtime; it does not create a second VM or frontend.
pub fn execute_shared_with_execution_mode(
    input: SharedInput,
    argv: Vec<String>,
    mode: quench_runtime::ExecutionMode,
) -> Result<SharedCompletion, String> {
    execute_shared_with_teardown(input, argv, mode, Teardown::Free)
}

/// What becomes of an entry's runtime once the entry finishes.
#[derive(Clone, Copy)]
pub(crate) enum Teardown {
    /// Dropped: an embedding or a Worker's thread goes on after the entry.
    Free,
    /// Ended for the exit that follows (`Runtime::end_for_process_exit`): the CLI's process
    /// exits once its entry finishes.
    ProcessExit,
}

/// An entry's runtime, ended by its `Teardown` on every path out of the entry.
pub(crate) struct EntryRuntime {
    runtime: std::mem::ManuallyDrop<Runtime<NodeHost>>,
    teardown: Teardown,
}

impl EntryRuntime {
    pub(crate) fn new(runtime: Runtime<NodeHost>, teardown: Teardown) -> Self {
        Self {
            runtime: std::mem::ManuallyDrop::new(runtime),
            teardown,
        }
    }
}

impl std::ops::Deref for EntryRuntime {
    type Target = Runtime<NodeHost>;
    fn deref(&self) -> &Self::Target {
        &self.runtime
    }
}

impl std::ops::DerefMut for EntryRuntime {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.runtime
    }
}

impl Drop for EntryRuntime {
    fn drop(&mut self) {
        match self.teardown {
            // SAFETY: `runtime` is dropped once, here, and never used again.
            Teardown::Free => unsafe { std::mem::ManuallyDrop::drop(&mut self.runtime) },
            // SAFETY: `runtime` is ended once, here, and never used again.
            Teardown::ProcessExit => unsafe {
                quench_runtime::Runtime::end_for_process_exit(&mut self.runtime)
            },
        }
    }
}

fn execute_shared_with_teardown(
    input: SharedInput,
    argv: Vec<String>,
    mode: quench_runtime::ExecutionMode,
    teardown: Teardown,
) -> Result<SharedCompletion, String> {
    run_node_worker(move || {
        execute_shared_on_worker(
            input,
            argv,
            None,
            mode,
            teardown,
            None,
            crate::host::HostCapabilities::all(),
        )
    })
}

/// Resumes `input`'s entry from `rest`, the runtime a build-time evaluation saved at its first
/// wait for input (`aot::prefix::reach_wait`): the entry does not run again, and the event loop
/// waits for that input as the evaluated run would have.
pub(crate) fn resume_shared(
    input: SharedInput,
    argv: Vec<String>,
    rest: Vec<u8>,
) -> Result<SharedCompletion, String> {
    run_node_worker(move || {
        execute_shared_on_worker(
            input,
            argv,
            None,
            DEFAULT_MODE,
            Teardown::ProcessExit,
            Some(rest),
            crate::host::HostCapabilities::all(),
        )
    })
}

/// Node entry worker lifecycle, including the platform signal-mask transition.
pub fn run_node_worker<T: Send + 'static>(
    execute: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    #[cfg(target_os = "linux")]
    let (_parent_mask, worker_mask) =
        crate::modules::process_signals_state::ParentSignalMask::block_for_worker()
            .map_err(|error| format!("runtime worker signal mask: {error}"))?;
    let work = move || {
        #[cfg(target_os = "linux")]
        worker_mask
            .restore()
            .map_err(|error| format!("runtime execution signal mask: {error}"))?;
        execute()
    };
    // The worker's stack, and with it every thread-local the runtime keeps, lies at one fixed
    // address, so a runtime saved from an earlier run that names them maps back valid
    // (`quench_alloc::run_on_fixed_stack`); where that range is taken, an ordinary thread.
    #[cfg(unix)]
    let work = match on_fixed_stack(work) {
        Ok(outcome) => return outcome,
        Err(work) => work,
    };
    std::thread::Builder::new()
        .name("quench-shared-exec".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(work)
        .map_err(|error| format!("runtime worker thread: {error}"))?
        .join()
        .unwrap_or_else(|_| Err("runtime worker panicked".into()))
}

/// Runs `work` on a thread whose stack lies at the fixed address (`quench_alloc::run_on_fixed_stack`):
/// its outcome where that range is free, else `work` itself, to run on an ordinary thread.
#[cfg(unix)]
fn on_fixed_stack<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Result<T, String>, impl FnOnce() -> Result<T, String> + Send + 'static> {
    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
    let slot = result.clone();
    let body: Box<dyn FnOnce() + Send> = Box::new(move || {
        let outcome = work();
        *slot.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(outcome);
    });
    match quench_alloc::run_on_fixed_stack(
        c"quench-shared-exec",
        quench_runtime::WORKER_STACK_SIZE,
        body,
    ) {
        Ok(_) => Ok(result
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
            .unwrap_or_else(|| Err("runtime worker panicked".into()))),
        Err(body) => Err(move || {
            body();
            result
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .take()
                .unwrap_or_else(|| Err("runtime worker panicked".into()))
        }),
    }
}

/// Run a `worker_threads` Worker's entry on the calling (worker) thread.
pub(crate) fn execute_worker(
    input: SharedInput,
    argv: Vec<String>,
    worker: crate::modules::worker_shared_vm::WorkerContext,
    mode: quench_runtime::ExecutionMode,
    capabilities: crate::host::HostCapabilities,
) -> Result<SharedCompletion, String> {
    execute_shared_on_worker(
        input,
        argv,
        Some(worker),
        mode,
        Teardown::Free,
        None,
        capabilities,
    )
}

/// The CLI compiles what it loads: the source and WebAssembly frontends, installed before
/// anything reads source text, the entry's goal included (a `.ts` file's module syntax is
/// the front end's answer, `commonjs::detect_source_kind_for_path`). A static image's support
/// has no source frontend, and enables Wasm only where its program reaches it
/// (`aot::image_driver`), so these routes stay out of its executable.
fn enable_loading_frontends() {
    #[cfg(feature = "source")]
    {
        crate::host::enable_dynamic_source();
        crate::host::enable_wasm();
    }
}

/// This process's executable (`std::env::current_exe`), read once: a P0 start had asked the
/// kernel seven times (2026-11-29). Kept in this module, whose statics a dump never carries
/// (`aot::image::UNDUMPED`): a mapped start reads its own.
pub fn current_executable() -> std::io::Result<PathBuf> {
    static EXECUTABLE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    EXECUTABLE
        .get_or_init(|| std::env::current_exe().ok())
        .clone()
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "the executable's path is unknown",
            )
        })
}

/// Resolve the Node executable used by embeddings and guest child launches.
/// A colocated CLI handles Node arguments; otherwise the embedding owns that entry.
pub fn executable_path() -> std::io::Result<PathBuf> {
    // The parallel-test harness launches its worker through `run-parallel`,
    // then redirects child CLI invocations to the selected Quench executable.
    // Report that selected Node-compatible CLI as `process.execPath` in both
    // parent and child processes so diagnostics and spawn behavior match.
    if let Some(executable) = std::env::var_os("QUENCH_NODE_TEST_EXECUTABLE") {
        return Ok(PathBuf::from(executable));
    }
    let executable = current_executable()?;
    Ok(executable
        .parent()
        .map(|parent| {
            parent.join(if cfg!(windows) {
                "quench.exe"
            } else {
                "quench"
            })
        })
        .filter(|path| path.is_file())
        .unwrap_or(executable))
}
