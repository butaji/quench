//! `ReadableStream.prototype.pipeTo` and `pipeThrough`: Node's `readableStreamPipeTo`, its
//! `run`/`step` loop and its shutdown actions.

use super::readable::field::{CLOSED, PROMISE, STORED_ERROR};
use super::readable::{self, ReadSteps, new_request, request};
use super::writable::{self, field::READY};
use super::{
    Brand, Context, Dictionary, Done, Outcome, WebError, arg, attempt, create_error, deferred,
    dictionary, fail, flag, get, is, is_undefined, literal, mark_handled, num, optional, put,
    put_flag, put_num, record, rejected, resolved, resolved_undefined, same, settle,
    settle_undefined, slots, state_of, this_state, throw, upon,
};
use crate::modules::host_members::members;
use quench_runtime::{RootId, RootedError};

#[path = "pipe/dispatch.rs"]
mod dispatch;
#[path = "pipe/shutdown.rs"]
mod shutdown;
#[path = "pipe/steps.rs"]
mod steps;
#[path = "pipe/watchers.rs"]
mod watchers;

pub(crate) use dispatch::member;
pub(crate) use shutdown::*;
pub(crate) use steps::*;
pub(crate) use watchers::*;

members!(
    Member,
    "webPipe",
    [
        StepReady,
        StepFailed,
        Stepped,
        RunFailed,
        WaitWritten,
        WaitSettled,
        WaitFailed,
        ShutdownWritten,
        ShutdownFailed,
        ActionDone,
        ActionFailed,
        SourceErrored,
        DestErrored,
        SourceClosed,
        Nop,
        Abort,
        AllFulfilled,
        AllRejected,
    ]
);

/// A pipe's state: Node's `readableStreamPipeTo` closure variables.
mod field {
    pub(crate) use crate::modules::keys::SOURCE;
    pub(super) const DEST: &str = "dest";
    pub(crate) use crate::modules::keys::READER;
    pub(crate) use crate::modules::keys::WRITER;
    pub(super) const PREVENT_CLOSE: &str = "preventClose";
    pub(super) const PREVENT_ABORT: &str = "preventAbort";
    pub(crate) use crate::modules::keys::LISTENER;
    pub(crate) use crate::modules::keys::PREVENT_CANCEL;
    pub(crate) use crate::modules::keys::SIGNAL;
    pub(super) const SHUTTING_DOWN: &str = "shuttingDown";
    pub(super) const CURRENT_WRITE: &str = "currentWrite";
    /// An `Promise.all` aggregate's fields.
    pub(super) const REMAINING: &str = "remaining";
}
use field::*;

/// A shutdown action (`shutdownWithAnAction`'s `action`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    AbortDest,
    CancelSource,
    CloseDest,
    /// The abort signal's: abort the destination and cancel the source, as not prevented.
    Signal,
}

impl Action {
    const ALL: [Self; 4] = [
        Self::AbortDest,
        Self::CancelSource,
        Self::CloseDest,
        Self::Signal,
    ];
}

fn validate_signal(c: &mut Context<'_>, signal: RootId) -> Done {
    crate::modules::util_shared_vm::validate_abort_signal(c, signal, "options.signal")
}

/// The validated `(preventClose, preventAbort, preventCancel, signal)` of pipe options.
fn pipe_options(
    c: &mut Context<'_>,
    args: &[RootId],
    index: usize,
) -> Result<(bool, bool, bool, RootId), RootedError> {
    let options = dictionary(c, args, index, "options", Dictionary::ObjectsAndNull)?;
    let prevent_abort = optional(c, options, PREVENT_ABORT)?;
    let prevent_cancel = optional(c, options, PREVENT_CANCEL)?;
    let prevent_close = optional(c, options, PREVENT_CLOSE)?;
    let signal = optional(c, options, SIGNAL)?;
    validate_signal(c, signal)?;
    let prevent_abort = c.truthy_rooted(prevent_abort)?;
    let prevent_cancel = c.truthy_rooted(prevent_cancel)?;
    let prevent_close = c.truthy_rooted(prevent_close)?;
    Ok((prevent_close, prevent_abort, prevent_cancel, signal))
}

/// The transform's `readable` and `writable` sides: a ReadableStream and a WritableStream.
fn transform_ends(c: &mut Context<'_>, transform: RootId) -> Result<(RootId, RootId), RootedError> {
    let readable = optional(c, transform, "readable")?;
    if !is(c, readable, Brand::ReadableStream)? {
        return Err(throw(
            c,
            WebError::ArgType("transform.readable", "ReadableStream", readable),
        ));
    }
    let writable = optional(c, transform, "writable")?;
    let Some(dest) = state_of(c, writable, Brand::WritableStream)? else {
        return Err(throw(
            c,
            WebError::ArgType("transform.writable", "WritableStream", writable),
        ));
    };
    Ok((readable, dest))
}

/// Neither end of a pipe may be locked.
fn ensure_unlocked(c: &mut Context<'_>, source: RootId, dest: RootId) -> Done {
    if readable::is_locked(c, source)? {
        return Err(throw(
            c,
            WebError::InvalidState("The ReadableStream is locked"),
        ));
    }
    if writable::is_locked(c, dest)? {
        return Err(throw(
            c,
            WebError::InvalidState("The WritableStream is locked"),
        ));
    }
    Ok(())
}

pub(crate) fn pipe_through(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let source = this_state(c, this, Brand::ReadableStream)?;
    let transform = arg(c, args, 0);
    let (readable, dest) = transform_ends(c, transform)?;
    let (prevent_close, prevent_abort, prevent_cancel, signal) = pipe_options(c, args, 1)?;
    ensure_unlocked(c, source, dest)?;
    let promise = pipe(
        c,
        source,
        dest,
        prevent_close,
        prevent_abort,
        prevent_cancel,
        signal,
    )?;
    mark_handled(c, promise)?;
    Ok(readable)
}

pub(crate) fn pipe_to(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match super::attempt(pipe_to_steps(c, this, args))? {
        Ok(promise) => Ok(promise),
        Err(error) => rejected(c, error),
    }
}

fn pipe_to_steps(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let source = this_state(c, this, Brand::ReadableStream)?;
    let destination = arg(c, args, 0);
    let Some(dest) = state_of(c, destination, Brand::WritableStream)? else {
        return Err(throw(
            c,
            WebError::ArgType("transform.writable", "WritableStream", destination),
        ));
    };
    let (prevent_close, prevent_abort, prevent_cancel, signal) = pipe_options(c, args, 1)?;
    ensure_unlocked(c, source, dest)?;
    pipe(
        c,
        source,
        dest,
        prevent_close,
        prevent_abort,
        prevent_cancel,
        signal,
    )
}

/// The pipe's options, and that it is not yet shutting down.
fn put_pipe_flags(
    c: &mut Context<'_>,
    pipe: RootId,
    (prevent_close, prevent_abort, prevent_cancel): (bool, bool, bool),
) -> Done {
    for (name, value) in [
        (PREVENT_CLOSE, prevent_close),
        (PREVENT_ABORT, prevent_abort),
        (PREVENT_CANCEL, prevent_cancel),
        (SHUTTING_DOWN, false),
    ] {
        put_flag(c, pipe, name, value)?;
    }
    Ok(())
}

/// `readableStreamPipeTo(source, dest, preventClose, preventAbort, preventCancel, signal)`.
pub(crate) fn pipe(
    c: &mut Context<'_>,
    source: RootId,
    dest: RootId,
    prevent_close: bool,
    prevent_abort: bool,
    prevent_cancel: bool,
    signal: RootId,
) -> Outcome {
    let reader = match super::attempt(readable::default_reader(c, source))? {
        Ok(reader) => slots(c, reader)?,
        Err(error) => return rejected(c, error),
    };
    let writer = match super::attempt(writable::writer(c, dest))? {
        Ok(writer) => writer,
        Err(error) => return rejected(c, error),
    };
    put_flag(c, source, readable::field::DISTURBED, true)?;
    let promise = deferred(c)?;
    let current_write = resolved_undefined(c)?;
    let pipe = record(
        c,
        &[SOURCE, DEST, READER, WRITER, SIGNAL, PROMISE, CURRENT_WRITE],
        &[source, dest, reader, writer, signal, promise, current_write],
    )?;
    put_pipe_flags(c, pipe, (prevent_close, prevent_abort, prevent_cancel))?;
    if !subscribe_signal(c, pipe, signal)? {
        return Ok(promise);
    }
    let run = run(c, pipe)?;
    mark_handled(c, run)?;
    watch_ends(c, source, dest, reader, writer, pipe)?;
    shutdown_if_dest_closed(c, dest, pipe)?;
    Ok(promise)
}
