//! Strict AOT's first stage of partial evaluation: the entry runs at build time, against the
//! build-time realm, until it reads its first dynamic input. What it computes from static
//! inputs alone (its sources, the realm, constants) is the same in every later run, so the
//! image keeps only its effects. A run that reads no dynamic input at all leaves a residual
//! program of effects alone: the bytes it wrote to stdout and stderr, in order, and its exit
//! status, which an image replays with no engine.
//!
//! A dynamic input is anything a later run may see differently: a host operation outside
//! `STATIC_OPERATIONS` (files, the terminal, timers, the network, child processes, ...), which
//! the gate refuses before it runs, so a build never makes the program's effects; the process
//! identity and environment (`process.argv`, `process.env`, ...), which stay lazy and are
//! host operations too; and the clock, the local time zone and `Math.random`, which the
//! runtime notes (`quench_runtime::clock::note_input`). The run ends at its first dynamic input,
//! since nothing after it can change the outcome.
use quench_runtime::{NativeContext, RootId, RootedError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// The host operations a build-time run may make: they read and write only the realm and
/// the host's own state, write the process's output (`processStreamWrite`), which the run
/// records (`record`), or answer whether a stream is a terminal as the run assumes
/// (`processStreamTerminal`, `answer`). Every other operation is a dynamic input.
const STATIC_OPERATIONS: &[&str] = &[
    // `require` and its builtin views load the program's own modules and builtins, which
    // a strict graph names statically: the sources the image is compiled from.
    "asyncTickInvoke",
    "bufferFrom",
    "builtinExportValues",
    "consoleGlobalInitialize",
    "consoleWrite",
    "consoleWritePlain",
    "moduleParentSet",
    "moduleRunMain",
    "processEmitExitEvent",
    // The exit status, which the image exits with.
    "processExit",
    "processExitCodeGet",
    "processExitCodeSet",
    "processGlobalGet",
    "processGlobalSet",
    // process.stdin is a plain Readable whose operations keep host state: asking for input
    // (`processStdinRead`) only marks a read wanted, and the event loop's wait for it is
    // where the evaluation ends (`process_stdin_shared_vm::poll`).
    "processStdin",
    "processStdinDestroy",
    "processStdinPause",
    "processStdinRead",
    "processStdinRef",
    "processStreamTerminal",
    "processStreamWrite",
    "reallyExit",
    "require",
];

/// Whether this process evaluates an entry at build time (`begin`).
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the entry's own code runs (`arm`): the host's start-up before it is the realm's.
static ARMED: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<State> = Mutex::new(State {
    effects: Vec::new(),
    refusal: None,
    answers: Vec::new(),
    choice: None,
    unasked: None,
    rest: None,
    alone: false,
    held: (Vec::new(), Vec::new(), Vec::new()),
});

struct State {
    effects: Vec<(i32, Vec<u8>)>,
    refusal: Option<String>,
    /// The answers this run assumes to the questions it may ask (`answer`).
    answers: Vec<(Question, bool)>,
    /// A question the run asked with no answer assumed.
    choice: Option<Question>,
    /// With `Some`, the run answers a question it assumes no answer to with no, and notes it
    /// here in the order asked (`begin_spine`); with `None`, it ends there (`choice`).
    unasked: Option<Vec<Question>>,
    /// The runtime as the run left it at its first wait for input, or why it cannot be saved
    /// (`reach_wait`).
    rest: Option<Result<Vec<u8>, String>>,
    /// Whether standard input was the run's sole pending source at that wait (`reach_wait`).
    alone: bool,
    /// The host operations the saved runtime holds (`reach_wait`).
    held: HeldOperations,
}

/// A yes-or-no dynamic input: a run per answer specializes it, and the image asks it as it
/// starts to choose among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    /// Whether the descriptor is a terminal.
    Terminal(i32),
    /// Whether the environment variable is set to the value.
    Environment(String, String),
    /// Whether the console colorizes what it writes to the descriptor (`shouldColorize`),
    /// as the environment and whether the descriptor is a terminal decide.
    Colorize(i32),
}

/// This process's environment, as `getColorDepth` reads it.
struct ProcessEnvironment;

impl crate::modules::color_depth::Environment for ProcessEnvironment {
    type Text = Vec<u8>;

    fn variable(&self, name: &str) -> Option<Vec<u8>> {
        std::env::var_os(name).map(|value| std::os::unix::ffi::OsStringExt::into_vec(value))
    }

    fn has(&self, name: &str) -> bool {
        std::env::var_os(name).is_some()
    }
}

impl Question {
    /// The question's answer in this process, as an image asks it as it starts.
    pub(crate) fn holds(&self) -> bool {
        match self {
            // SAFETY: `isatty` reads only the descriptor number.
            Self::Terminal(fd) => unsafe { libc::isatty(*fd) == 1 },
            Self::Environment(name, value) => {
                std::env::var_os(name).is_some_and(|set| set == value.as_str())
            }
            // SAFETY: as above.
            Self::Colorize(fd) => {
                crate::modules::color_depth::should_colorize(&ProcessEnvironment, unsafe {
                    libc::isatty(*fd) == 1
                })
            }
        }
    }

    /// The question as its key: `tty:FD` or `env:NAME=VALUE`.
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Terminal(fd) => format!("tty:{fd}"),
            Self::Environment(name, value) => format!("env:{name}={value}"),
            Self::Colorize(fd) => format!("color:{fd}"),
        }
    }

    pub(crate) fn of_key(key: &str) -> Result<Self, String> {
        let malformed = || format!("malformed build-time question {key}");
        match key.split_once(':').ok_or_else(malformed)? {
            ("tty", fd) => Ok(Self::Terminal(fd.parse().map_err(|_| malformed())?)),
            ("color", fd) => Ok(Self::Colorize(fd.parse().map_err(|_| malformed())?)),
            ("env", binding) => {
                let (name, value) = binding.split_once('=').ok_or_else(malformed)?;
                Ok(Self::Environment(name.to_owned(), value.to_owned()))
            }
            _ => Err(malformed()),
        }
    }
}

/// The host operations a saved runtime's host functions run, and apart, per set of globals no
/// loaded code names, those only the global object holds for them
/// (`quench_runtime::Runtime::held_host_operations`); then the opcodes its programs run
/// (`quench_runtime::Runtime::held_opcodes`).
pub(crate) type HeldOperations = (Vec<u32>, Vec<(Vec<String>, Vec<u32>)>, Vec<u16>);

/// What a build-time run left: its effects in order; a question it asked with no answer
/// assumed, which a run per answer specializes; or the first other dynamic input it read.
pub(crate) enum Residual {
    Effects(Vec<(i32, Vec<u8>)>),
    /// The run's effects up to its first wait for input, the runtime there as a snapshot or why
    /// it cannot be saved, the host operations its host functions run, and whether standard input
    /// was its sole pending source there (no timer, immediate or other source).
    Waiting(
        Vec<(i32, Vec<u8>)>,
        Result<Vec<u8>, String>,
        HeldOperations,
        bool,
    ),
    Question(Question),
    Dynamic(String),
}

/// Makes this process's entry run a build-time evaluation, which assumes each of `answers`.
pub(crate) fn begin(answers: Vec<(Question, bool)>) {
    STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .answers = answers;
    ACTIVE.store(true, Ordering::Relaxed);
}

/// Makes this process's entry run a build-time evaluation that assumes each of `answers`, and
/// no to every other question it asks, which `unasked` lists: one run makes the variant of
/// all those noes, where a run that ended at each new question took one run per question more.
pub(crate) fn begin_spine(answers: Vec<(Question, bool)>) {
    STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .unasked = Some(Vec::new());
    begin(answers);
}

/// The questions a `begin_spine` run answered no to without an assumed answer, in the order asked.
pub(crate) fn unasked() -> Vec<Question> {
    STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .unasked
        .take()
        .unwrap_or_default()
}

/// The answer to `question` the run assumes; with none, no under `begin_spine`, or else notes
/// the question and asks the caller to end the run (`stop`) with `None`.
pub(crate) fn answer(question: Question) -> Option<bool> {
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let assumed = state
        .answers
        .iter()
        .find(|(assumed, _)| *assumed == question)
        .map(|(_, value)| *value);
    if assumed.is_some() {
        return assumed;
    }
    if let Some(unasked) = state.unasked.as_mut() {
        if !unasked.contains(&question) {
            unasked.push(question);
        }
        return Some(false);
    }
    state.choice.get_or_insert(question);
    None
}

/// Whether `process.env` still holds this process's environment unread: a question about
/// a variable then asks about the environment the image runs in.
pub(crate) fn environment_unread(context: &mut NativeContext<'_>) -> Result<bool, RootedError> {
    let process = crate::modules::process_shared_vm::process_root(context)?;
    context.is_pending_lazy_data_property_rooted(process, "env")
}

/// Whether the console colorizes what it writes to descriptor `fd`, asked as a question
/// (`Question::Colorize`) while a build-time run holds `process.env` unread; `None` otherwise,
/// when the caller reads the environment itself.
pub(crate) fn colorize(
    context: &mut NativeContext<'_>,
    fd: i32,
) -> Result<Option<bool>, RootedError> {
    if !armed() || !environment_unread(context)? {
        return Ok(None);
    }
    answer(Question::Colorize(fd))
        .map(Some)
        .ok_or_else(|| stop(context))
}

/// Ends the run, before whatever it was about to do: a guest `try` cannot catch it.
pub(crate) fn stop(context: &mut NativeContext<'_>) -> RootedError {
    context.execution_interrupt_handle().request_termination();
    match context.check_execution_interrupt() {
        Err(error) => error,
        Ok(()) => RootedError::host("build-time evaluation stopped"),
    }
}

#[inline]
pub(crate) fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

#[inline]
pub(crate) fn armed() -> bool {
    ARMED.load(Ordering::Relaxed)
}

/// The entry's own code starts: from here every host operation passes the gate, and the
/// runtime notes the inputs it reads, ending the run at the first (`end_at`). The process
/// identity and environment must still be unread: start-up that read them would have handed
/// the entry this process's values.
pub(crate) fn arm(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    if !active() {
        return Ok(());
    }
    let process = crate::modules::process_shared_vm::process_root(context)?;
    for name in ["env", "argv"] {
        if !context.is_pending_lazy_data_property_rooted(process, name)? {
            refuse(format!("process.{name} (read during start-up)"));
        }
    }
    for name in ["stdout", "stderr"] {
        let key = context.string_rooted(name);
        let stream = context.get_property_rooted(process, key)?;
        if !context.is_pending_lazy_data_property_rooted(stream, "isTTY")? {
            refuse(format!("process.{name}.isTTY (read during start-up)"));
        }
    }
    let interrupt = context.execution_interrupt_handle();
    quench_runtime::clock::watch_inputs(end_at(interrupt.clone()));
    ARMED.store(true, Ordering::Relaxed);
    bound(interrupt);
    Ok(())
}

/// The callback that ends the run at `interrupt`: the first input decides the outcome
/// (`finish`), so the run's later work could only be wasted.
fn end_at(interrupt: quench_runtime::ExecutionInterrupt) -> impl Fn() + Send + Sync + 'static {
    move || interrupt.request_termination()
}

/// The engine work (`quench_runtime::clock::now_work`, typical-host nanoseconds) a build-time
/// run may do: a run past it reads as dynamic, as one that read an input. Build-time
/// evaluation is a specialization pass, and every such pass is total (core law): a program
/// that never ends, or computes long before any input, leaves its run to the image instead of
/// the compile. The run is interpreted (`aot::strict::evaluate`), which charges its work at
/// the same points on every run and host, so the same program always gives the same image.
/// The compile waits on the run, so the budget is compile latency: 20 ms keeps a run that
/// reads an input only after its setup (V8-v7 splay builds its tree, then reads the clock)
/// within a C compiler's time for the same program, where 100 ms was most of it.
const WORK_BUDGET: u64 = 20_000_000;

/// Ends the run once its work passes `WORK_BUDGET`.
fn bound(interrupt: quench_runtime::ExecutionInterrupt) {
    quench_runtime::clock::bound_work(WORK_BUDGET, move || {
        refuse(format!(
            "more build-time work than its budget ({WORK_BUDGET} work units)"
        ));
        interrupt.request_termination();
    });
}

/// The host modules whose every operation reads and writes only the realm and the host's own
/// state, by operation name prefix: events, streams and readline (`readline_shared_vm`
/// notes its clock reads as inputs). What they reach outside the realm they reach through
/// other host operations, which pass the gate themselves.
const STATIC_MODULES: &[&str] = &["emitter", "readline", "stream"];

/// Whether the gate lets host operation `name` run.
pub(crate) fn admits(name: &str) -> bool {
    STATIC_OPERATIONS.contains(&name)
        || STATIC_MODULES.iter().any(|module| name.starts_with(module))
}

/// The dynamic input host operation `name` reads, as a diagnostic names it.
pub(crate) fn input_of(name: &str) -> String {
    match name {
        "processIdentityInitialize" => "the process identity (process.argv, execPath, pid)".into(),
        "processEnvInitialize" => "the environment (process.env)".into(),
        _ => format!("the host operation {name}"),
    }
}

/// Notes the first dynamic input of the run: an input the runtime noted before it (the
/// clock, `quench_runtime::clock::note_input`) came first. A run that reached its wait for input has ended there
/// (`reach_wait`): what its unwinding runs past the wait reads no input of the program's.
pub(crate) fn refuse(what: String) {
    let first = quench_runtime::clock::first_input().map_or(what, str::to_owned);
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if state.rest.is_none() {
        state.refusal.get_or_insert(first);
    }
}

/// The callback the gate runs in place of a refused operation: it ends the run, which a
/// guest `try` cannot catch, before the operation has any effect.
pub(crate) fn refused(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Err(stop(context))
}

/// Records a write of `bytes` to the process's descriptor `fd`, in place of making it.
/// Makes again a write a build-time run recorded (`record`), as a strict image's replay makes it:
/// a closed or failing descriptor ends it, as Node's stdio writes ignore such a failure.
pub(crate) fn replay(fd: i32, bytes: &[u8]) {
    let mut written = 0;
    while written < bytes.len() {
        // SAFETY: the range lies inside `bytes`.
        let count =
            unsafe { libc::write(fd, bytes[written..].as_ptr().cast(), bytes.len() - written) };
        if count <= 0 {
            return;
        }
        written += count as usize;
    }
}

pub(crate) fn record(fd: i32, bytes: Vec<u8>) {
    STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .effects
        .push((fd, bytes));
}

/// What the run left once it ended.
pub(crate) fn finish() -> Residual {
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(refusal) = state.refusal.take() {
        return Residual::Dynamic(refusal);
    }
    if let Some(question) = state.choice.take() {
        return Residual::Question(question);
    }
    if let Some(input) = quench_runtime::clock::first_input() {
        return Residual::Dynamic(input.to_owned());
    }
    let effects = std::mem::take(&mut state.effects);
    match state.rest.take() {
        Some(rest) => {
            Residual::Waiting(effects, rest, std::mem::take(&mut state.held), state.alone)
        }
        None => Residual::Effects(effects),
    }
}

/// The error a build-time run ends its event loop with at its first wait for input.
pub(crate) const REACHED_WAIT: &str = "build-time evaluation reached its first wait for input";

/// The event loop is about to wait for input, with nothing running and no job pending: the
/// run ends here, keeping the runtime as a snapshot (`Residual::Waiting`), which an image
/// restores to wait for the same input. `alone` is whether stdin is the only work pending.
/// A wait whose state cannot be saved is still recorded, without a snapshot: the reason is
/// kept in its place, and the run ends with that error.
pub(crate) fn reach_wait(
    runtime: &mut quench_runtime::Runtime<crate::NodeHost>,
    program: &quench_runtime::ResidualProgram,
    alone: bool,
) -> String {
    let rest = runtime.snapshot_at_rest(program, |host, writer| host.write_snapshot(writer, true));
    let outcome = match &rest {
        Ok(_) => REACHED_WAIT.to_owned(),
        Err(error) => error.clone(),
    };
    let (operations, lazy) = runtime.held_host_operations();
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    state.rest = Some(rest);
    state.alone = alone;
    state.held = (operations, lazy, runtime.held_opcodes());
    outcome
}
