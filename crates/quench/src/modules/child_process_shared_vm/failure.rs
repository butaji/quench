//! Spawn failure and success as the guest observes them: the error and close of a child that
//! never started, and the `spawn` event of one that did, each delivered on the next tick.
use super::*;
use crate::modules::js::is_undefined;

/// The argument position of a failed spawn's tail arguments, after the child and the started
/// record.
const TAIL_ARG: usize = 2;

/// Failure still owns genuine guest pipe streams, but never an OS child.
/// SDK onErrorNT ordering: set exitCode, destroy stdin, emit error, drain outputs;
/// close follows all counted output close events and never emits spawn/exit.
pub(crate) fn spawn_failed(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let child = args[0];
    let started = args[1];
    let tail = args[TAIL_ARG];
    // A native spawn error can arrive after the JS constructor returned and
    // its timeout was installed. Clear it as soon as failure is known; waiting
    // for stdio close can let that timer kill the runner's parent process.
    clear_spawn_timeout(context, child)?;
    let data = context.object_rooted()?;
    set_checked(context, data, "child", child, CHILD_RESULT_OWNER)?;
    set_checked(context, data, "started", started, CHILD_RESULT_OWNER)?;
    set_checked(context, data, "tail", tail, CHILD_RESULT_OWNER)?;
    let remaining = watch_failed_streams(context, child, data)?;
    let remaining = context.number(remaining as f64);
    set_checked(context, data, "remaining", remaining, CHILD_RESULT_OWNER)?;
    let callback = context.host_function_with_data(
        crate::host::shared_vm::operation!("childProcessSpawnFailedRun"),
        data,
    )?;
    defer_next_tick(context, callback)?;
    Ok(context.undefined())
}

/// Clears a spawn's timeout, which the constructor installed on the child.
fn clear_spawn_timeout(context: &mut NativeContext<'_>, child: RootId) -> Result<(), RootedError> {
    let timeout = property(context, child, "__quenchTimeout")?;
    if !is_undefined(context, timeout) {
        let global = context.global_root()?;
        let clear_timeout = property(context, global, "clearTimeout")?;
        let undefined = context.undefined();
        context.call_rooted(clear_timeout, undefined, &[timeout])?;
    }
    Ok(())
}

/// Records the child's stdio streams on `data` and counts the close each one owes, starting from
/// the one the failure's own completion owes.
fn watch_failed_streams(
    context: &mut NativeContext<'_>,
    child: RootId,
    data: RootId,
) -> Result<usize, RootedError> {
    let mut remaining = 1;
    for name in ["stdout", "stderr"] {
        let stream = property(context, child, name)?;
        set_checked(context, data, name, stream, CHILD_RESULT_OWNER)?;
        if context.is_object_rooted(stream)? {
            remaining += 1;
            let closed = context.host_function_with_data(
                crate::host::shared_vm::operation!("childProcessSpawnFailedClosed"),
                data,
            )?;
            let once = property(context, stream, "once")?;
            let event = context.string_rooted("close");
            context.call_rooted(once, stream, &[event, closed])?;
        }
    }
    Ok(remaining)
}

/// Schedules `callback` on `process.nextTick`.
fn defer_next_tick(context: &mut NativeContext<'_>, callback: RootId) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let process = property(context, global, "process")?;
    let next_tick = property(context, process, "nextTick")?;
    context.call_rooted(next_tick, process, &[callback])?;
    Ok(())
}

fn emit_failure_event(
    context: &mut NativeContext<'_>,
    child: RootId,
    event: &str,
    arguments: &[RootId],
) -> Result<(), RootedError> {
    let emit = property(context, child, "emit")?;
    let event = context.string_rooted(event);
    let mut args = vec![event];
    args.extend_from_slice(arguments);
    context.call_rooted(emit, child, &args)?;
    Ok(())
}

pub(crate) fn spawn_failed_run(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let child = property(context, data, "child")?;
    // Node clears a spawn timeout when the asynchronous spawn error arrives.
    // Some launch errors (notably an invalid cwd) are reported after the
    // timeout was installed, even though no process exists to time out.
    clear_spawn_timeout(context, child)?;
    let started = property(context, data, "started")?;
    let errno = property(context, started, "errorNumber")?;
    set_checked(context, child, "exitCode", errno, CHILD_RESULT_OWNER)?;
    let null = context.null();
    set_checked(context, child, "_handle", null, CHILD_RESULT_OWNER)?;
    let stdin = property(context, child, "stdin")?;
    if context.is_object_rooted(stdin)? {
        let destroy = property(context, stdin, "destroy")?;
        context.call_rooted(destroy, stdin, &[])?;
    }
    let error = failure_error(context, data, child, started, errno)?;
    emit_failure_event(context, child, "error", &[error])?;
    queue_failed_flush(context, data)
}

/// The error a failed spawn emits: its message names the syscall and the file, and it carries the
/// code, errno, syscall, path and spawn arguments.
fn failure_error(
    context: &mut NativeContext<'_>,
    data: RootId,
    child: RootId,
    started: RootId,
    errno: RootId,
) -> Result<RootId, RootedError> {
    let file = property(context, child, "spawnfile")?;
    let file_text = context.to_string(file)?;
    let syscall = if file_text.is_empty() {
        "spawn".to_owned()
    } else {
        format!("spawn {file_text}")
    };
    let code = property(context, started, "errorCode")?;
    let code_text = context.to_string(code)?;
    let error = context.error_rooted(&format!("{syscall} {code_text}"))?;
    set_checked(context, error, "code", code, CHILD_RESULT_OWNER)?;
    set_checked(context, error, "errno", errno, CHILD_RESULT_OWNER)?;
    set_checked_string(context, error, "syscall", &syscall, CHILD_RESULT_OWNER)?;
    if !file_text.is_empty() {
        set_checked(context, error, "path", file, CHILD_RESULT_OWNER)?;
    }
    let tail = property(context, data, "tail")?;
    set_checked(context, error, "spawnargs", tail, CHILD_RESULT_OWNER)?;
    Ok(error)
}

/// Queues the failed child's flush as a shared immediate, after the current tick and microtask
/// drain, like other owned native close completions in the host scheduler.
fn queue_failed_flush(
    context: &mut NativeContext<'_>,
    data: RootId,
) -> Result<RootId, RootedError> {
    let callback = context.host_function_with_data(
        crate::host::shared_vm::operation!("childProcessSpawnFailedFlush"),
        data,
    )?;
    let shared = node_state(context);
    let id = shared
        .borrow_mut()
        .scheduler
        .reserve_shared_immediate_id()
        .ok_or_else(|| RootedError::host("Child close completion IDs exhausted"))?;
    let callback = context.retain(callback)?;
    let undefined = context.undefined();
    let receiver = match context.retain(undefined) {
        Ok(root) => root,
        Err(error) => {
            context.release_root(callback);
            return Err(error);
        }
    };
    shared.borrow_mut().scheduler.queue_shared_immediate(
        id,
        crate::modules::shared_event_loop::SharedImmediateOwner::Host,
        crate::modules::shared_event_loop::SharedCallback {
            execution: None,
            callback,
            receiver,
            args: Vec::new(),
        },
    );
    Ok(undefined)
}

pub(crate) fn spawn_failed_flush(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let null = context.null();
    for name in ["stdout", "stderr"] {
        let stream = property(context, data, name)?;
        if context.is_object_rooted(stream)? {
            let push = property(context, stream, "push")?;
            context.call_rooted(push, stream, &[null])?;
            let resume = property(context, stream, "resume")?;
            context.call_rooted(resume, stream, &[])?;
        }
    }
    failed_close_progress(context, data)?;
    Ok(context.undefined())
}

fn failed_close_progress(context: &mut NativeContext<'_>, data: RootId) -> Result<(), RootedError> {
    let remaining = property(context, data, "remaining")?;
    let remaining = context
        .rooted_value(remaining)
        .and_then(|v| v.as_number())
        .ok_or_else(|| RootedError::host("spawn failure close count missing"))?
        - 1.0;
    let value = context.number(remaining);
    set_checked(context, data, "remaining", value, CHILD_RESULT_OWNER)?;
    if remaining == 0.0 {
        let child = property(context, data, "child")?;
        let code = property(context, child, "exitCode")?;
        let signal = property(context, child, "signalCode")?;
        emit_failure_event(context, child, "close", &[code, signal])?;
    }
    Ok(())
}

pub(crate) fn spawn_failed_closed(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    failed_close_progress(context, data)?;
    Ok(context.undefined())
}

pub(crate) fn spawn_succeeded(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let child = args[0];
    let callback = context.host_function_with_data(
        crate::host::shared_vm::operation!("childProcessSpawnSucceededRun"),
        child,
    )?;
    defer_next_tick(context, callback)?;
    Ok(context.undefined())
}

pub(crate) fn spawn_succeeded_run(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let child = context.host_function_data()?;
    emit_failure_event(context, child, "spawn", &[])?;
    Ok(context.undefined())
}
