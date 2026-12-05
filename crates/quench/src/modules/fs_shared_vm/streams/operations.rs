//! A stream's I/O operations: running `fs` calls, completing their callbacks from the
//! immediate queue, and closing or destroying a stream once its operation finishes.

use super::options::custom_operation;
use super::{Slot, slot};
use crate::modules::fs_shared_vm::{api, ops};
use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, closure, get, get_slot, put,
};
use crate::modules::shared_event_loop::{SharedCallback, SharedImmediateOwner};
use crate::modules::stream_shared_vm::{attempt, truthy_member};
use quench_runtime::{RootId, RootedError};

/// Run `callback(...args)` from the immediate queue.
pub(crate) fn complete(
    c: &mut Context<'_>,
    callback: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let mut values = vec![callback];
    values.extend_from_slice(args);
    let invoke = closure(
        c,
        crate::host::shared_vm::operation!("fsStreamComplete"),
        "",
        &values,
    )?;
    let shared = crate::modules::js::node_state(c);
    let id = shared
        .borrow_mut()
        .scheduler
        .reserve_shared_immediate_id()
        .ok_or_else(|| RootedError::host("fs stream completion identifiers exhausted"))?;
    let invoke = c.retain(invoke)?;
    let undefined = c.undefined();
    let receiver = c.retain(undefined)?;
    shared.borrow_mut().scheduler.queue_shared_immediate(
        id,
        SharedImmediateOwner::Host,
        SharedCallback {
            execution: None,
            callback: invoke,
            receiver,
            args: Vec::new(),
        },
    );
    Ok(())
}

/// The completion `complete` queued: `callback(...args)`.
pub(crate) fn complete_operation(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let environment = c.host_function_data()?;
    let values = c.array_like_values_rooted(environment)?;
    let undefined = c.undefined();
    c.call_rooted(values[0], undefined, &values[1..])
}

/// A host operation's outcome as a callback's arguments: `(null, ...values)` or `(error)`.
pub(super) fn settle(
    c: &mut Context<'_>,
    result: Result<Vec<RootId>, RootId>,
    callback: RootId,
) -> Result<(), RootedError> {
    match result {
        Ok(values) => {
            let mut args = vec![c.null()];
            args.extend(values);
            complete(c, callback, &args)
        }
        Err(error) => complete(c, callback, &[error]),
    }
}

/// Run one of `fs`'s sync operations; a thrown error becomes the operation's error.
pub(super) fn host_operation(
    c: &mut Context<'_>,
    op: ops::Op,
    args: &[RootId],
) -> Result<Result<RootId, RootId>, RootedError> {
    attempt(api::run(c, op, api::Flavor::Sync, args))
}

/// `kFs.open(path, flags, mode, cb)`.
pub(super) fn open(
    c: &mut Context<'_>,
    stream: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let path = get(c, stream, "path")?;
    let flags = get(c, stream, "flags")?;
    let mode = get(c, stream, "mode")?;
    if let Some(open) = custom_operation(c, stream, "open")? {
        let operations = get_slot(c, stream, Slot::Fs)?;
        c.call_rooted(open, operations, &[path, flags, mode, callback])?;
        return Ok(());
    }
    let result = host_operation(c, ops::Op::Open, &[path, flags, mode])?;
    settle(c, result.map(|fd| vec![fd]), callback)
}

/// `kFs.close(fd, cb)`.
fn close_descriptor(
    c: &mut Context<'_>,
    stream: RootId,
    fd: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if let Some(close) = custom_operation(c, stream, "close")? {
        let operations = get_slot(c, stream, Slot::Fs)?;
        c.call_rooted(close, operations, &[fd, callback])?;
        return Ok(());
    }
    let result = host_operation(c, ops::Op::Close, &[fd])?;
    settle(c, result.map(|_| Vec::new()), callback)
}

/// `kFs.fsync(fd, cb)`.
fn sync_descriptor(
    c: &mut Context<'_>,
    stream: RootId,
    fd: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if let Some(fsync) = custom_operation(c, stream, "fsync")? {
        let operations = get_slot(c, stream, Slot::Fs)?;
        c.call_rooted(fsync, operations, &[fd, callback])?;
        return Ok(());
    }
    let result = host_operation(c, ops::Op::Fsync, &[fd])?;
    settle(c, result.map(|_| Vec::new()), callback)
}

/// `close(stream, err, cb)`: sync first when `flush` asks, then close the descriptor.
fn close_stream(
    c: &mut Context<'_>,
    stream: RootId,
    error: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let fd = get(c, stream, "fd")?;
    if !c.truthy_rooted(fd)? {
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[error])?;
        return Ok(());
    }
    if truthy_member(c, stream, "flush")? {
        let after = closure(
            c,
            crate::host::shared_vm::operation!("fsStreamFlushed"),
            "",
            &[stream, error, callback],
        )?;
        return sync_descriptor(c, stream, fd, after);
    }
    finish_close(c, stream, error, callback)
}

/// `_close(stream, err, cb)`.
fn finish_close(
    c: &mut Context<'_>,
    stream: RootId,
    error: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let fd = get(c, stream, "fd")?;
    let after = closure(
        c,
        crate::host::shared_vm::operation!("fsStreamClosed"),
        "",
        &[error, callback],
    )?;
    close_descriptor(c, stream, fd, after)?;
    let null = c.null();
    put(c, stream, "fd", null)
}

pub(crate) fn flushed(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, error, callback] = captures(c)?;
    let flush_error = arg(c, args, 0);
    let error = if c.truthy_rooted(error)? {
        error
    } else {
        flush_error
    };
    finish_close(c, stream, error, callback)?;
    Ok(c.undefined())
}

/// `(er) => cb(er || err)`.
pub(crate) fn closed(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [error, callback] = captures(c)?;
    let close_error = arg(c, args, 0);
    let error = if c.truthy_rooted(close_error)? {
        close_error
    } else {
        error
    };
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])
}

/// `_destroy(err, cb)`: close once the operation in progress finishes.
pub(crate) fn destroy(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
    let busy = get_slot(c, this, Slot::IsPerformingIo)?;
    if c.truthy_rooted(busy)? {
        let after = closure(
            c,
            crate::host::shared_vm::operation!("fsStreamIoDone"),
            "",
            &[this, error, callback],
        )?;
        let event = slot(c, Slot::IoDone)?;
        call_method(c, this, "once", &[event, after])?;
    } else {
        close_stream(c, this, error, callback)?;
    }
    Ok(c.undefined())
}

pub(crate) fn io_done(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, error, callback] = captures(c)?;
    let io_error = arg(c, args, 0);
    let error = if c.truthy_rooted(error)? {
        error
    } else {
        io_error
    };
    close_stream(c, stream, error, callback)?;
    Ok(c.undefined())
}

/// Emits the stream's `kIoDone` event with `error`.
pub(super) fn emit_io_done(
    c: &mut Context<'_>,
    stream: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    let event = slot(c, Slot::IoDone)?;
    crate::modules::stream_shared_vm::emit_key(c, stream, event, &[error]).map(drop)
}
