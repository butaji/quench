//! Starting a child process. The request is read from its JS values first, the process is
//! started and its waiter and record installed, and what starting came to is written back
//! last: JS reads and writes stay at the two edges, the operating system's effects between.

use super::{
    child_cwd, poll, poll_interval, property, property_cwd, property_string, send_exit,
    set_command_arg0, spawn_error_code, string_array, unreaped_exit_status, Cancellation,
    CHILD_RESULT_OWNER, NEXT_CHILD_PROCESS_ID,
};
use crate::host::node_host::{
    ChildHandlePhase, ChildProcessEvent, CloseEvent, PollSlot, SharedChildProcess,
};
use crate::modules::child_process_class_shared_vm::{STDERR, STDOUT};
use crate::modules::child_process_input_shared_vm::Input;
use crate::modules::child_process_ipc_shared_vm::Serialization;
use crate::modules::child_process_options_shared_vm::Identity;
use crate::modules::child_process_output_shared_vm::Output;
use crate::modules::handle_state::RefState;
use crate::modules::child_process_stdio_shared_vm::{
    self as stdio_shared, Configured, Specification,
};
use crate::modules::js::{node_state, set_checked, set_checked_string};
use quench_runtime::{NativeContext, RootId, RootedError};
use std::process::{Child, Command};
use std::sync::{atomic::Ordering, mpsc, Arc, Mutex};

/// Where `spawn`'s arguments and options sit among its JS values, after the file.
const ARGUMENTS: usize = 1;
const OPTIONS: usize = 2;

/// A spawn as its JS values describe it: `[file, args, options]` and the normalized stdio.
struct Request {
    file: String,
    arguments: Vec<String>,
    argv0: Option<String>,
    cwd: Option<String>,
    env: Option<RootId>,
    serialization: Serialization,
    identity: Identity,
    stdio: Vec<Specification>,
}

/// What starting a child came to: a running child, or the failure Node reports
/// asynchronously (`errorCode`, `errorMessage`, `errorNumber`).
enum Start {
    Running {
        id: u64,
        pid: u32,
    },
    Failed {
        code: String,
        message: String,
        errno: Option<i32>,
    },
}

/// `spawn(file, args, options)` with its normalized `stdio`: the start record
/// `{ piped, id, pid, errorCode, errorMessage, errorNumber }`.
pub(super) fn spawn_child_with_stdio(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    stdio: Vec<Specification>,
) -> Result<RootId, RootedError> {
    let request = request(context, args, stdio)?;
    let mut command = command(context, &request)?;
    let configured = child_cwd(context, &mut command, request.cwd.as_deref())
        .and_then(|_| stdio_shared::configure(&mut command, &request.stdio, request.serialization));
    request.identity.configure(&mut command);
    let start =
        match configured.and_then(|configured| command.spawn().map(|child| (child, configured))) {
            Ok((child, configured)) => run(context, &request.stdio, child, configured)?,
            Err(error) => failed(context, &request.file, &error)?,
        };
    start_record(context, &request.stdio, start)
}

/// The argument at `index` when it is present and not nullish.
fn present_arg(context: &NativeContext<'_>, args: &[RootId], index: usize) -> Option<RootId> {
    args.get(index)
        .copied()
        .filter(|root| !crate::modules::js::is_nullish(context, *root))
}

/// The file and argument list `spawn` names, read from its JS values.
fn requested_command(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<(String, Vec<String>), RootedError> {
    let Some(command_arg) = args.first().copied() else {
        let error = context.type_error_rooted("The \"file\" argument must be of type string")?;
        return Err(context.throw(error));
    };
    let file = context
        .string_text(command_arg)?
        .ok_or_else(|| RootedError::host("validated child file missing"))?;
    let arguments = present_arg(context, args, ARGUMENTS)
        .map(|root| string_array(context, root))
        .transpose()?
        .unwrap_or_default();
    Ok((file, arguments))
}

/// Reads the request from its JS values (the edge in).
fn request(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    stdio: Vec<Specification>,
) -> Result<Request, RootedError> {
    let (file, arguments) = requested_command(context, args)?;
    let options = present_arg(context, args, OPTIONS);
    let text = |context: &mut NativeContext<'_>, name| match options {
        Some(root) => property_string(context, root, name),
        None => Ok(None),
    };
    let argv0 = text(context, "argv0")?;
    let cwd = options
        .map(|root| property_cwd(context, root))
        .transpose()?
        .flatten();
    let env = options
        .map(|root| property(context, root, "env"))
        .transpose()?
        .filter(|root| context.is_object_rooted(*root).unwrap_or(false));
    let serialization = text(context, "serialization")?
        .and_then(|mode| Serialization::from_mode(&mode))
        .unwrap_or_default();
    let identity = Identity::from_options(context, options)?;
    Ok(Request {
        file,
        arguments,
        argv0,
        cwd,
        env,
        serialization,
        identity,
        stdio,
    })
}

/// The command the request names, its environment applied.
fn command(context: &mut NativeContext<'_>, request: &Request) -> Result<Command, RootedError> {
    let mut command = Command::new(&request.file);
    set_command_arg0(&mut command, request.argv0.as_deref());
    command.args(&request.arguments);
    if let Some(env) = request.env {
        crate::modules::child_process_env_shared_vm::configure(context, &mut command, env)?;
    }
    Ok(command)
}

/// Installs a started child: its inherited streams, its waiter and its record.
fn run(
    context: &mut NativeContext<'_>,
    stdio: &[Specification],
    mut child: Child,
    configured: Configured,
) -> Result<Start, RootedError> {
    if let Err(error) = stdio_shared::activate_inherited_streams(context, stdio) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let id = NEXT_CHILD_PROCESS_ID.fetch_add(1, Ordering::Relaxed);
    let pid = child.id();
    let (streams, ipc) = Streams::take(&mut child, configured);
    let (sender, events) = mpsc::channel();
    #[cfg(not(unix))]
    {
        if let Some(stdout) = child.stdout.take() {
            super::spawn_reader(stdout, sender.clone(), true);
        }
        if let Some(stderr) = child.stderr.take() {
            super::spawn_reader(stderr, sender.clone(), false);
        }
    }
    let (cancel, reap) = waiter(child, pid, sender)?;
    let shared = node_state(context);
    let mut shared = shared.borrow_mut();
    shared.poll_on(PollSlot::ChildIpc, |runtime, program, _| {
        crate::modules::child_process_ipc_shared_vm::poll(runtime, program)
    });
    shared.poll_on(PollSlot::Child, poll);
    let record = streams.record(cancel, ipc, events, reap, stdio);
    shared.child_processes.insert(id, record);
    Ok(Start::Running { id, pid })
}

/// A started child's standard and extra streams, as its record holds them.
struct Streams {
    stdin: Input,
    #[cfg(unix)]
    stdout_pipe: Output,
    #[cfg(unix)]
    stderr_pipe: Output,
    #[cfg(unix)]
    extra_inputs: Vec<(usize, Input)>,
    #[cfg(unix)]
    extra_outputs: Vec<(usize, Output)>,
}

impl Streams {
    fn take(
        child: &mut Child,
        configured: Configured,
    ) -> (
        Self,
        Option<crate::modules::child_process_ipc_shared_vm::IpcChannel>,
    ) {
        #[cfg(unix)]
        {
            let _ = child;
            let [stdin, stdout, stderr] = configured.pipes;
            let (extra_inputs, extra_outputs) = configured
                .extra_pipes
                .into_iter()
                .map(|(index, input, output)| {
                    (
                        (index, Input::new(Some(std::fs::File::from(input)))),
                        (index, Output::new(Some(output))),
                    )
                })
                .unzip();
            let streams = Self {
                stdin: Input::new(stdin.map(std::fs::File::from)),
                stdout_pipe: Output::new(stdout),
                stderr_pipe: Output::new(stderr),
                extra_inputs,
                extra_outputs,
            };
            (streams, configured.ipc)
        }
        #[cfg(not(unix))]
        (
            Self {
                stdin: Input::new(child.stdin.take()),
            },
            configured.ipc,
        )
    }

    fn record(
        self,
        cancel: Cancellation,
        ipc: Option<crate::modules::child_process_ipc_shared_vm::IpcChannel>,
        events: mpsc::Receiver<ChildProcessEvent>,
        reap: mpsc::Sender<()>,
        stdio: &[Specification],
    ) -> SharedChildProcess {
        SharedChildProcess {
            cancel,
            referenced: RefState::Referenced,
            close: CloseEvent::Pending,
            handle_phase: ChildHandlePhase::Open,
            child: None,
            stdout: None,
            stderr: None,
            #[cfg(unix)]
            stdout_pipe: self.stdout_pipe,
            #[cfg(unix)]
            stderr_pipe: self.stderr_pipe,
            stdin_stream: None,
            stdin: self.stdin,
            #[cfg(unix)]
            extra_inputs: self.extra_inputs,
            #[cfg(unix)]
            extra_outputs: self.extra_outputs,
            ipc,
            ipc_pipe: None,
            events,
            reap: Some(reap),
            stdout_terminal: !stdio[STDOUT].piped(),
            stderr_terminal: !stdio[STDERR].piped(),
        }
    }
}

/// Starts the thread that waits for the child and reports its exit; the child's
/// cancellation and the sender whose drop lets the waiter reap it.
fn waiter(
    child: Child,
    pid: u32,
    sender: mpsc::Sender<ChildProcessEvent>,
) -> Result<(Cancellation, mpsc::Sender<()>), RootedError> {
    // Keep cancellation ownership if OS wait-thread creation fails.
    let owner = Arc::new(Mutex::new(Some(child)));
    let thread_owner = owner.clone();
    let (cancel, cancellation) = Cancellation::new(pid);
    let (reap, reaping) = mpsc::channel::<()>();
    // The loop's wake signal belongs to the spawning thread.
    let signal = crate::modules::napi::thread_wake().ok();
    let wake = move || {
        if let Some(signal) = &signal {
            crate::modules::napi::notify_wake(signal);
        }
    };
    let spawned = std::thread::Builder::new()
        .name("quench-child-wait".into())
        .spawn(move || wait_and_report(&thread_owner, pid, cancellation, &reaping, &sender, wake));
    if let Err(error) = spawned {
        if let Some(mut child) = owner.lock().expect("child ownership poisoned").take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        return Err(RootedError::host(error.to_string()));
    }
    Ok((cancel, reap))
}

/// The waiter thread: waits for the child, reports its exit and wakes the loop.
fn wait_and_report(
    owner: &Mutex<Option<Child>>,
    pid: u32,
    cancellation: Option<mpsc::Receiver<()>>,
    reaping: &mpsc::Receiver<()>,
    sender: &mpsc::Sender<ChildProcessEvent>,
    wake: impl Fn(),
) {
    let report = |status| {
        send_exit(sender, status);
        wake();
    };
    let mut child = owner
        .lock()
        .expect("child ownership poisoned")
        .take()
        .expect("child waiter owns process");
    let status = match cancellation {
        Some(cancellation) => wait_cancellable(&mut child, &cancellation),
        None => match unreaped_exit_status(pid) {
            // Observe the exit leaving the child unreaped: as under Node, a signal still
            // reaches it until the loop delivers its exit, which drops `reap` and lets this
            // waiter reap it.
            Some(status) => {
                report(Some(status));
                let _ = reaping.recv();
                let _ = child.wait();
                return;
            }
            None => child.wait().ok(),
        },
    };
    report(status);
}

/// Waits for the child, killing it on cancellation. Linux pidfd cancellation preserves
/// identity while wait blocks; the fallback serializes cancellation with the sole owner.
fn wait_cancellable(
    child: &mut Child,
    cancellation: &mpsc::Receiver<()>,
) -> Option<std::process::ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Err(_) => return None,
            Ok(None) => {}
        }
        match cancellation.recv_timeout(poll_interval()) {
            // Normal removal follows observed exit. If initialization failed first, a
            // disconnect still stops and reaps the actual process.
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = child.kill();
                return child.wait().ok();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Whether a spawn failure is one Node reports asynchronously, through the child's `error`
/// event; any other is thrown at once.
fn reported_later(errno: Option<i32>) -> bool {
    #[cfg(unix)]
    return errno.is_some_and(|number| {
        matches!(
            number,
            libc::EACCES | libc::EAGAIN | libc::EMFILE | libc::ENFILE | libc::ENOENT
        )
    });
    #[cfg(not(unix))]
    {
        let _ = errno;
        true
    }
}

/// A failed spawn: thrown at once (`spawn CODE` with `errno`, `code`, `syscall`), or the
/// failure the start record reports.
fn failed(
    context: &mut NativeContext<'_>,
    file: &str,
    error: &std::io::Error,
) -> Result<Start, RootedError> {
    let errno = error.raw_os_error();
    let code = spawn_error_code(errno);
    if !reported_later(errno) {
        let exception = context.error_rooted(&format!("spawn {code}"))?;
        if let Some(errno) = errno {
            let errno = context.number(-f64::from(errno));
            set_checked(context, exception, "errno", errno, CHILD_RESULT_OWNER)?;
        }
        set_checked_string(context, exception, "code", &code, CHILD_RESULT_OWNER)?;
        set_checked_string(context, exception, "syscall", "spawn", CHILD_RESULT_OWNER)?;
        return Err(context.throw(exception));
    }
    let message = format!("spawn {file} {code}");
    Ok(Start::Failed {
        code,
        message,
        errno: errno.map(|number| -number),
    })
}

/// Writes what starting came to as the start record (the edge out).
fn start_record(
    context: &mut NativeContext<'_>,
    stdio: &[Specification],
    start: Start,
) -> Result<RootId, RootedError> {
    let result = context.object_rooted()?;
    let flags = stdio
        .iter()
        .map(|specification| context.boolean(specification.piped()))
        .collect::<Vec<_>>();
    let flags = context.array_rooted(&flags)?;
    set_checked(context, result, "piped", flags, CHILD_RESULT_OWNER)?;
    let (id, pid, failure) = match start {
        Start::Running { id, pid } => (id, Some(pid), None),
        Start::Failed {
            code,
            message,
            errno,
        } => (0, None, Some((code, message, errno))),
    };
    let id = context.number(id as f64);
    set_checked(context, result, "id", id, CHILD_RESULT_OWNER)?;
    let pid = match pid {
        Some(pid) => context.number(f64::from(pid)),
        None => context.null(),
    };
    set_checked(context, result, "pid", pid, CHILD_RESULT_OWNER)?;
    write_failure(context, result, failure.as_ref())?;
    Ok(result)
}

/// The start record's failure fields: `errorCode`, `errorMessage` and `errorNumber`, each
/// `null` for a child that started.
fn write_failure(
    context: &mut NativeContext<'_>,
    result: RootId,
    failure: Option<&(String, String, Option<i32>)>,
) -> Result<(), RootedError> {
    let (code, message, errno) = match failure {
        Some((code, message, errno)) => (Some(code.as_str()), Some(message.as_str()), *errno),
        None => (None, None, None),
    };
    for (name, text) in [("errorCode", code), ("errorMessage", message)] {
        let value = match text {
            Some(text) => context.string_rooted(text),
            None => context.null(),
        };
        set_checked(context, result, name, value, CHILD_RESULT_OWNER)?;
    }
    let errno = match errno {
        Some(number) => context.number(f64::from(number)),
        None => context.null(),
    };
    set_checked(context, result, "errorNumber", errno, CHILD_RESULT_OWNER)
}
