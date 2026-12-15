//! The loop's poll of every child: each child's input and output progress is drained into the
//! events it yields in order, the exit and close are delivered, and a finished child is retired.
use super::hooks::{dispatch, dispatch_exit, Payload};
use super::*;
use crate::host::node_host::ChildProcessEvent; // AUDIT(TOD-2543 #31) open work order (do it, then delete this comment; never delete it unfixed): drive lifecycle transitions from events here, so the close test is a match on ChildHandlePhase, not a seven-term check per poll.
use crate::host::node_host::{ChildHandlePhase, CloseEvent, ExitFact, SharedChildProcess};
use crate::modules::child_process_input_shared_vm::Progress as InputProgress;

/// A child's exit as the waiter observed it: its code and signal name.

/// What one drain of a child yields to the poll: its streams, the events in order, the exit it
/// observed, the close it is ready for, and its input progress.
struct ChildDrain {
    child: Option<RootId>,
    stdout: Option<RootId>,
    stderr: Option<RootId>,
    events: Vec<ChildProcessEvent>,
    exit: Option<ExitFact>,
    close: Option<ExitFact>,
    input: InputProgress,
}

pub(crate) fn poll(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    let ids = shared_state
        .borrow()
        .child_processes
        .keys()
        .copied()
        .collect::<Vec<_>>();
    let mut progressed = false;
    for id in ids {
        progressed |= poll_child(runtime, program, shared_state, id)?;
    }
    Ok(progressed)
}

/// Polls one child: queues its input callbacks, dispatches its events, delivers its close, and
/// retires it once both are delivered. Returns whether anything happened.
fn poll_child(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    id: u64,
) -> Result<bool, String> {
    let raw_ipc_closed = raw_ipc_closed(state, id);
    let Some(drain) = drain_child(state, id, raw_ipc_closed) else {
        return Ok(false);
    };
    let mut progressed = drain.input.progressed;
    crate::modules::child_process_input_shared_vm::queue(runtime, program, drain.input.callbacks)?;
    let Some(child) = drain
        .child
        .filter(|_| drain.stdout.is_some() && drain.stderr.is_some())
    else {
        return Ok(progressed);
    };
    progressed |= !drain.events.is_empty();
    for event in drain.events {
        dispatch_event(
            runtime,
            program,
            state,
            id,
            child,
            event,
            drain.exit.as_ref(),
        )?;
    }
    let closed = deliver_close(runtime, program, state, id, child, drain.close)?;
    let retired = retire_finished(runtime, state, id);
    Ok(progressed || closed || retired)
}

/// Delivers a child's close once: its `close` event carries the exit's code and signal.
fn deliver_close(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    id: u64,
    child: RootId,
    close: Option<ExitFact>,
) -> Result<bool, String> {
    let Some((code, signal)) = close else {
        return Ok(false);
    };
    if let Some(process) = state.borrow_mut().child_processes.get_mut(&id) {
        process.close = CloseEvent::Dispatched;
    }
    dispatch_exit(runtime, program, child, "close", code, signal.as_deref())?;
    Ok(true)
}

/// Whether the child's raw IPC pipe is closed, or it has none.
fn raw_ipc_closed(state: &std::cell::RefCell<crate::host::SharedNodeState>, id: u64) -> bool {
    let state = state.borrow();
    state
        .child_processes
        .get(&id)
        .and_then(|p| p.ipc_pipe)
        .is_none_or(|pipe| crate::modules::pipe_binding::is_closed(&state, pipe))
}

/// Takes one child's progress for this poll, in the order it happened: its input, its
/// observed events, its output pipes, then its exit and close facts. `None` when the child is
/// gone.
fn drain_child(
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    id: u64,
    raw_ipc_closed: bool,
) -> Option<ChildDrain> {
    let mut state = state.borrow_mut();
    let process = state.child_processes.get_mut(&id)?;
    settle_handle_phase(process);
    let input = poll_inputs(process);
    let observed = take_observed(process);
    request_outputs_after_exit(process, &observed);
    let mut events = output_pipe_events(process);
    mark_terminal_streams(process, &events);
    events.extend(observed);
    let exit = record_exit(process, &events);
    let close = close_ready(process, raw_ipc_closed, &input)
        .then(|| process.handle_phase.exit().cloned())
        .flatten();
    Some(ChildDrain {
        child: process.child,
        stdout: process.stdout,
        stderr: process.stderr,
        events,
        exit,
        close,
        input,
    })
}

/// A closing handle becomes closed once its exit has been taken for this poll.
fn settle_handle_phase(process: &mut SharedChildProcess) {
    if let ChildHandlePhase::Closing(exit) = &mut process.handle_phase {
        process.handle_phase = ChildHandlePhase::Closed(std::mem::take(exit));
    }
}

/// Drains the child's stdin and extra inputs, merging their callbacks and progress.
fn poll_inputs(process: &mut SharedChildProcess) -> InputProgress {
    let mut input = process.stdin.progress();
    #[cfg(unix)]
    for (_, extra) in &mut process.extra_inputs {
        let progress = extra.progress();
        input.progressed |= progress.progressed;
        input.callbacks.extend(progress.callbacks);
    }
    input
}

/// The waiter's events are taken before the pipes are read, so output written before an
/// observed exit is read too, and reaches its streams first, as the pipes' readiness precedes
/// the exit notification in Node.
fn take_observed(process: &mut SharedChildProcess) -> Vec<ChildProcessEvent> {
    let mut observed = Vec::new();
    while let Ok(event) = process.events.try_recv() {
        observed.push(event);
    }
    observed
}

/// Once the child exits, Node resumes the output streams no guest consumes
/// (`flushStdio`) so they reach EOF and the child can close: one host read per
/// poll until each pipe ends.
fn request_outputs_after_exit(process: &mut SharedChildProcess, observed: &[ChildProcessEvent]) {
    #[cfg(not(unix))]
    let _ = (process, observed);
    #[cfg(unix)]
    if process.handle_phase.exit().is_some()
        || observed
            .iter()
            .any(|event| matches!(event, ChildProcessEvent::Exit(_, _)))
    {
        process.stdout_pipe.request();
        process.stderr_pipe.request();
        for (_, pipe) in &mut process.extra_outputs {
            pipe.request();
        }
    }
}

/// The events of the child's output pipes this poll read: stdout and stderr, then the extra
/// outputs by index.
#[cfg(unix)]
fn output_pipe_events(process: &mut SharedChildProcess) -> Vec<ChildProcessEvent> {
    use crate::modules::child_process_output_shared_vm::Progress;
    let mut events = Vec::new();
    for (pipe, stdout) in [
        (&mut process.stdout_pipe, true),
        (&mut process.stderr_pipe, false),
    ] {
        match pipe.progress() {
            Progress::Idle => {}
            Progress::Data(bytes) => events.push(if stdout {
                ChildProcessEvent::Stdout(bytes)
            } else {
                ChildProcessEvent::Stderr(bytes)
            }),
            Progress::End => events.push(if stdout {
                ChildProcessEvent::StdoutEnd
            } else {
                ChildProcessEvent::StderrEnd
            }),
        }
    }
    for (index, pipe) in &mut process.extra_outputs {
        match pipe.progress() {
            Progress::Idle => {}
            Progress::Data(bytes) => events.push(ChildProcessEvent::ExtraStdout(*index, bytes)),
            Progress::End => events.push(ChildProcessEvent::ExtraStdoutEnd(*index)),
        }
    }
    events
}

#[cfg(not(unix))]
fn output_pipe_events(_: &mut SharedChildProcess) -> Vec<ChildProcessEvent> {
    Vec::new()
}

/// Records which output streams ended in this poll's events.
fn mark_terminal_streams(process: &mut SharedChildProcess, events: &[ChildProcessEvent]) {
    if events
        .iter()
        .any(|event| matches!(event, ChildProcessEvent::StdoutEnd))
    {
        process.stdout_terminal = true;
    }
    if events
        .iter()
        .any(|event| matches!(event, ChildProcessEvent::StderrEnd))
    {
        process.stderr_terminal = true;
    }
}

/// The last exit among this poll's events, which the child now holds as its exit.
fn record_exit(process: &mut SharedChildProcess, events: &[ChildProcessEvent]) -> Option<ExitFact> {
    let exit = events.iter().rev().find_map(|event| match event {
        ChildProcessEvent::Exit(code, signal) => Some((*code, signal.clone())),
        ChildProcessEvent::Stdout(..)
        | ChildProcessEvent::Stderr(..)
        | ChildProcessEvent::ExtraStdout(..)
        | ChildProcessEvent::StdoutEnd
        | ChildProcessEvent::StderrEnd
        | ChildProcessEvent::ExtraStdoutEnd(..) => None,
    })?;
    process.handle_phase = ChildHandlePhase::Closing(exit.clone());
    Some(exit)
}

/// Whether the child is ready for its close: its streams, exit, IPC and inputs are all done and
/// its close has not been dispatched.
fn close_ready(process: &SharedChildProcess, raw_ipc_closed: bool, input: &InputProgress) -> bool {
    raw_ipc_closed  // AUDIT(TOD-2543 #31) open work order (do it, then delete this comment; never delete it unfixed): replace this seven-term conjunction with one transition of ChildHandlePhase; each term becomes a state fact, not a per-poll test.
        && process.close == CloseEvent::Pending
        && process.stdout_terminal
        && process.stderr_terminal
        && process.handle_phase.exit().is_some()
        && process.ipc.as_ref().is_none_or(|channel| channel.closed())
        && !process.stdin.has_pending()
        && io_closed(process)
        && input.callbacks.is_empty()
}

/// The extra inputs and outputs of a child are all settled.
#[cfg(unix)]
fn io_closed(process: &SharedChildProcess) -> bool {
    process
        .extra_inputs
        .iter()
        .all(|(_, input)| !input.has_pending())
        && process
            .extra_outputs
            .iter()
            .all(|(_, output)| output.is_closed())
}

#[cfg(not(unix))]
fn io_closed(_: &SharedChildProcess) -> bool {
    true
}

/// Delivers one output event to the child's hooks, or the exit, which also lets the waiter reap
/// the child.
fn dispatch_event(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    id: u64,
    child: RootId,
    event: ChildProcessEvent,
    exit: Option<&ExitFact>,
) -> Result<(), String> {
    let Some((name, value, value2)) = output_call(event) else {
        return deliver_exit(runtime, program, state, id, child, exit);
    };
    dispatch(runtime, program, child, name, value, value2)
}

/// The hook name and payloads an output event carries; an exit carries none.
fn output_call(event: ChildProcessEvent) -> Option<(&'static str, Payload, Payload)> {
    Some(match event {
        ChildProcessEvent::Stdout(bytes) => ("stdout", Payload::Bytes(bytes), Payload::None),
        ChildProcessEvent::Stderr(bytes) => ("stderr", Payload::Bytes(bytes), Payload::None),
        ChildProcessEvent::ExtraStdout(index, bytes) => {
            ("extraStdout", Payload::Bytes(bytes), Payload::Index(index))
        }
        ChildProcessEvent::StdoutEnd => ("stdoutEnd", Payload::None, Payload::None),
        ChildProcessEvent::StderrEnd => ("stderrEnd", Payload::None, Payload::None),
        ChildProcessEvent::ExtraStdoutEnd(index) => {
            ("extraStdoutEnd", Payload::Index(index), Payload::None)
        }
        ChildProcessEvent::Exit(_, _) => return None,
    })
}

/// The loop delivers the exit: the waiter may reap the child now.
fn deliver_exit(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    id: u64,
    child: RootId,
    exit: Option<&ExitFact>,
) -> Result<(), String> {
    if let Some(process) = state.borrow_mut().child_processes.get_mut(&id) {
        process.reap = None;
    }
    if let Some((code, signal)) = exit {
        dispatch_exit(runtime, program, child, "exit", *code, signal.as_deref())?;
    }
    Ok(())
}

/// Removes a child whose close is dispatched and whose handle is closed, releasing its roots.
/// Returns whether it was removed.
fn retire_finished(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    id: u64,
) -> bool {
    let finished = state
        .borrow()
        .child_processes
        .get(&id)
        .is_some_and(|process| {
            process.close == CloseEvent::Dispatched
                && matches!(process.handle_phase, ChildHandlePhase::Closed(_))
        });
    if !finished {
        return false;
    }
    let process = state.borrow_mut().child_processes.remove(&id);
    if let Some(mut process) = process {
        drop(process.ipc.take());
        for root in [
            process.child,
            process.stdin_stream,
            process.stdout,
            process.stderr,
        ]
        .into_iter()
        .flatten()
        {
            runtime.release_root(root);
        }
    }
    true
}

/// Whether any child still holds the loop open: a referenced handle, pending input, a
/// referenced output, IPC work, or a stream that has not ended.
pub(crate) fn has_pending(
    shared_state: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
) -> bool {
    shared_state.borrow().child_processes.values().any(has_work)
}

#[cfg(unix)]
fn has_work(process: &SharedChildProcess) -> bool {
    (process.referenced.has_ref() && matches!(process.handle_phase, ChildHandlePhase::Open))
        || matches!(process.handle_phase, ChildHandlePhase::Closing(_))
        || process.stdin.has_pending()
        || process
            .extra_inputs
            .iter()
            .any(|(_, input)| input.has_pending())
        || process
            .extra_outputs
            .iter()
            .any(|(_, output)| output.is_referenced())
        || process
            .ipc
            .as_ref()
            .is_some_and(crate::modules::child_process_ipc_shared_vm::IpcChannel::parent_has_work)
        || process.stdout_pipe.is_referenced()
        || process.stderr_pipe.is_referenced()
}

#[cfg(not(unix))]
fn has_work(process: &SharedChildProcess) -> bool {
    process.referenced.has_ref() && process.handle_phase.exit().is_none()
        || !process.stdout_terminal
        || !process.stderr_terminal
        || process.stdin.has_pending()
}

pub(crate) const fn poll_interval() -> Duration {
    Duration::from_millis(1)
}
