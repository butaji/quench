//! `Worker` control and lifecycle: posting, references, termination, and the events the
//! event loop reports for a worker.

use super::channels::*;
use super::worker_thread::*;
use super::*;

pub(crate) fn worker_resource_has_ref(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let record = c.host_function_data()?;
    get(c, record, worker::REFERENCED)
}

/// A parent-side port listener re-emitting on the worker: `worker.emit(event, value)`.
pub(crate) fn worker_forward(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let worker = get(c, data, "0")?;
    let event = get(c, data, "1")?;
    let value = arg(c, args, 0);
    call_method(c, worker, "emit", &[event, value])
}

pub(crate) fn worker_post_message(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let record = worker_record(c, receiver)?;
    let port = get(c, record, worker::PORT)?;
    port_post_message(c, port, args)
}

pub(super) fn worker_reference(
    c: &mut Context<'_>,
    receiver: RootId,
    referenced: bool,
) -> Result<RootId, RootedError> {
    let record = worker_record(c, receiver)?;
    let flag = c.boolean(referenced);
    put(c, record, worker::REFERENCED, flag)?;
    super::super::set_worker_referenced(c, receiver, referenced)?;
    Ok(c.undefined())
}

pub(crate) fn worker_ref(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    worker_reference(c, receiver, true)
}

pub(crate) fn worker_unref(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    worker_reference(c, receiver, false)
}

/// `worker.terminate(callback)`: a promise of the exit code, also passed to `callback`.
pub(crate) fn worker_terminate(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let record = worker_record(c, receiver)?;
    let exit = get(c, record, worker::EXIT)?;
    let exit = if is_undefined(c, exit) {
        let promise = c.pending_promise_rooted()?;
        put(c, record, worker::EXIT, promise)?;
        if super::super::worker_exited(c, receiver)? {
            let undefined = c.undefined();
            c.resolve_promise_rooted(promise, undefined)?;
        } else {
            let resolve = c.host_function_named_with_data(
                crate::host::shared_vm::operation!("workerResolveExit"),
                "",
                promise,
            )?;
            crate::modules::stream_shared_vm::once(c, receiver, "exit", resolve)?;
        }
        promise
    } else {
        exit
    };
    super::super::terminate_worker(c, receiver)?;
    let callback = arg(c, args, 0);
    if c.is_callable_rooted(callback)? {
        let report = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("workerTerminateCallback"),
            "",
            callback,
        )?;
        call_method(c, exit, "then", &[report])?;
    }
    Ok(exit)
}

pub(crate) fn worker_resolve_exit(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let promise = c.host_function_data()?;
    let code = arg(c, args, 0);
    c.resolve_promise_rooted(promise, code)?;
    Ok(c.undefined())
}

pub(crate) fn worker_terminate_callback(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = c.host_function_data()?;
    let null = c.null();
    let code = arg(c, args, 0);
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[null, code])
}

/// Delivers one lifecycle event of `worker`: `online`, `error`, output or `exit`.
pub(crate) fn worker_event(
    c: &mut Context<'_>,
    worker: RootId,
    event: WorkerEvent,
) -> Result<(), RootedError> {
    let record = worker_record(c, worker)?;
    match event {
        WorkerEvent::Online => {
            let name = c.string_rooted("online");
            call_method(c, worker, "emit", &[name])?;
        }
        WorkerEvent::Error(error) => {
            let name = c.string_rooted("error");
            call_method(c, worker, "emit", &[name, error])?;
        }
        WorkerEvent::Output { stderr, chunk } => push_output(c, record, stderr, chunk)?,
        WorkerEvent::Exit(code) => emit_exit(c, worker, record, code)?,
    }
    Ok(())
}

pub(super) fn push_output(
    c: &mut Context<'_>,
    record: RootId,
    stderr: bool,
    chunk: RootId,
) -> Result<(), RootedError> {
    let stream = get(
        c,
        record,
        if stderr {
            worker::STDERR
        } else {
            worker::STDOUT
        },
    )?;
    call_method(c, stream, "push", &[chunk])?;
    Ok(())
}

/// A worker's exit: its port closes, its streams end, and its thread id becomes the exited one.
pub(super) fn emit_exit(
    c: &mut Context<'_>,
    worker: RootId,
    record: RootId,
    code: i32,
) -> Result<(), RootedError> {
    let port = get(c, record, worker::PORT)?;
    port_close(c, port, &[])?;
    let end = c.null();
    for name in [worker::STDOUT, worker::STDERR] {
        let stream = get(c, record, name)?;
        call_method(c, stream, "push", &[end])?;
    }
    let no = c.boolean(false);
    put(c, record, worker::REFERENCED, no)?;
    let exited = c.number(EXITED_THREAD_ID);
    put(c, record, worker::THREAD_ID, exited)?;
    let name = c.string_rooted("exit");
    let code = c.number(f64::from(code));
    call_method(c, worker, "emit", &[name, code])?;
    Ok(())
}
