//! `WritableStream` and `WritableStreamDefaultWriter` state transitions: creation, abort
//! and close, the in-flight requests, and the writer's write, release and close.

use super::controller::*;
use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, Key, Member as TableMember,
};

/// `createWritableStreamState()` on `object`.
pub(super) fn initialize_stream(c: &mut Context<'_>, object: RootId) -> Outcome {
    let closed = deferred(c)?;
    let requests = list::new(c)?;
    let stream = record(
        c,
        &[SELF, CLOSED_PROMISE, WRITE_REQUESTS],
        &[object, closed, requests],
    )?;
    set_state(c, stream, State::Writable)?;
    put_flag(c, stream, BACKPRESSURE, false)?;
    attach(c, object, Brand::WritableStream, stream)?;
    let holder = literal(c, &[PROMISE], &[closed])?;
    let symbol = intrinsic(c, key::IS_CLOSED)?;
    install_members(
        c,
        object,
        &[TableMember::Data(
            Key::Rooted(symbol),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[holder],
    )?;
    Ok(stream)
}

pub(super) fn set_error_function(c: &mut Context<'_>, object: RootId, function: RootId) -> Done {
    let symbol = intrinsic(c, key::ERROR_FUNCTION)?;
    install_members(
        c,
        object,
        &[TableMember::Data(
            Key::Rooted(symbol),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[function],
    )?;
    Ok(())
}

pub(crate) fn is_locked(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    present(c, stream, WRITER)
}

/// `setupWritableStreamDefaultWriter(writer, stream)`, after the brand check.
pub(super) fn initialize_writer(c: &mut Context<'_>, object: RootId, stream: RootId) -> Outcome {
    if is_locked(c, stream)? {
        return Err(throw(c, WebError::InvalidState("WritableStream is locked")));
    }
    let writer = record(c, &[SELF, STREAM], &[object, stream])?;
    attach(c, object, Brand::Writer, writer)?;
    put(c, stream, WRITER, object)?;
    let (ready, closed) = match state(c, stream)? {
        State::Writable => {
            let ready = if !close_queued_or_in_flight(c, stream)? && flag(c, stream, BACKPRESSURE)?
            {
                deferred(c)?
            } else {
                resolved_undefined(c)?
            };
            (ready, deferred(c)?)
        }
        State::Erroring => {
            let error = get(c, stream, STORED_ERROR)?;
            let ready = rejected(c, error)?;
            mark_handled(c, ready)?;
            (ready, deferred(c)?)
        }
        State::Closed => (resolved_undefined(c)?, resolved_undefined(c)?),
        State::Errored => {
            let error = get(c, stream, STORED_ERROR)?;
            let ready = rejected(c, error)?;
            let closed = rejected(c, error)?;
            mark_handled(c, ready)?;
            mark_handled(c, closed)?;
            (ready, closed)
        }
    };
    put(c, writer, READY, ready)?;
    put(c, writer, CLOSED, closed)?;
    Ok(writer)
}

/// `new WritableStreamDefaultWriter(stream)` from the module; returns its slots.
pub(crate) fn writer(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let classes = super::super::classes(c)?;
    let class = get(c, classes, Brand::Writer.name())?;
    let prototype = get(c, class, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    initialize_writer(c, object, stream)
}

/// `writableStreamAbort(stream, reason)`.
pub(crate) fn abort(c: &mut Context<'_>, stream: RootId, reason: RootId) -> Outcome {
    let current = state(c, stream)?;
    if current.is_finished() {
        return resolved_undefined(c);
    }
    let controller = get(c, stream, CONTROLLER)?;
    let abort_controller = get(c, controller, ABORT_CONTROLLER)?;
    let method = get(c, abort_controller, "abort")?;
    c.call_rooted(method, abort_controller, &[reason])?;
    let pending = get(c, stream, PENDING_ABORT)?;
    if !is_undefined(c, pending) {
        return get(c, pending, PROMISE);
    }
    let already = state(c, stream)? == State::Erroring;
    let reason = if already { c.undefined() } else { reason };
    let promise = deferred(c)?;
    let already_value = c.boolean(already);
    let request = record(
        c,
        &[PROMISE, REASON, WAS_ALREADY_ERRORING],
        &[promise, reason, already_value],
    )?;
    put(c, stream, PENDING_ABORT, request)?;
    if !already {
        start_erroring(c, stream, reason)?;
    }
    Ok(promise)
}

/// `writableStreamClose(stream)`.
pub(crate) fn close(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let current = state(c, stream)?;
    if current.is_finished() {
        return rejected_with(c, WebError::InvalidState("WritableStream is closed"));
    }
    let promise = deferred(c)?;
    put(c, stream, CLOSE_REQUEST, promise)?;
    let writer = get(c, stream, WRITER)?;
    if !is_undefined(c, writer) && flag(c, stream, BACKPRESSURE)? && current == State::Writable {
        let writer = slots(c, writer)?;
        let ready = get(c, writer, READY)?;
        settle_undefined(c, ready)?;
    }
    let controller = get(c, stream, CONTROLLER)?;
    controller_close(c, controller)?;
    Ok(promise)
}

pub(super) fn update_backpressure(c: &mut Context<'_>, stream: RootId, backpressure: bool) -> Done {
    let writer = get(c, stream, WRITER)?;
    if !is_undefined(c, writer) && flag(c, stream, BACKPRESSURE)? != backpressure {
        let writer = slots(c, writer)?;
        if backpressure {
            let ready = deferred(c)?;
            put(c, writer, READY, ready)?;
        } else {
            let ready = get(c, writer, READY)?;
            settle_undefined(c, ready)?;
        }
    }
    put_flag(c, stream, BACKPRESSURE, backpressure)
}

pub(super) fn start_erroring(c: &mut Context<'_>, stream: RootId, reason: RootId) -> Done {
    let controller = get(c, stream, CONTROLLER)?;
    set_state(c, stream, State::Erroring)?;
    put(c, stream, STORED_ERROR, reason)?;
    let writer = get(c, stream, WRITER)?;
    if !is_undefined(c, writer) {
        let writer = slots(c, writer)?;
        ensure_ready_rejected(c, writer, reason)?;
    }
    if !has_operation_in_flight(c, stream)? && flag(c, controller, STARTED)? {
        finish_erroring(c, stream)?;
    }
    Ok(())
}

pub(super) fn reject_close_and_closed(c: &mut Context<'_>, stream: RootId) -> Done {
    let stored = get(c, stream, STORED_ERROR)?;
    let request = get(c, stream, CLOSE_REQUEST)?;
    if !is_undefined(c, request) {
        fail(c, request, stored)?;
        clear(c, stream, CLOSE_REQUEST)?;
    }
    let closed = get(c, stream, CLOSED_PROMISE)?;
    mark_handled(c, closed)?;
    fail(c, closed, stored)?;
    let writer = get(c, stream, WRITER)?;
    if !is_undefined(c, writer) {
        let writer = slots(c, writer)?;
        let closed = get(c, writer, CLOSED)?;
        mark_handled(c, closed)?;
        fail(c, closed, stored)?;
    }
    Ok(())
}

pub(super) fn has_operation_in_flight(
    c: &mut Context<'_>,
    stream: RootId,
) -> Result<bool, RootedError> {
    Ok(present(c, stream, IN_FLIGHT_WRITE)? || present(c, stream, IN_FLIGHT_CLOSE)?)
}

pub(super) fn finish_in_flight_write_with_error(
    c: &mut Context<'_>,
    stream: RootId,
    error: RootId,
) -> Done {
    let request = get(c, stream, IN_FLIGHT_WRITE)?;
    fail(c, request, error)?;
    clear(c, stream, IN_FLIGHT_WRITE)?;
    deal_with_rejection(c, stream, error)
}

pub(super) fn finish_in_flight_write(c: &mut Context<'_>, stream: RootId) -> Done {
    let request = get(c, stream, IN_FLIGHT_WRITE)?;
    settle_undefined(c, request)?;
    clear(c, stream, IN_FLIGHT_WRITE)
}

pub(super) fn finish_in_flight_close_with_error(
    c: &mut Context<'_>,
    stream: RootId,
    error: RootId,
) -> Done {
    let request = get(c, stream, IN_FLIGHT_CLOSE)?;
    fail(c, request, error)?;
    clear(c, stream, IN_FLIGHT_CLOSE)?;
    let pending = get(c, stream, PENDING_ABORT)?;
    if !is_undefined(c, pending) {
        let promise = get(c, pending, PROMISE)?;
        fail(c, promise, error)?;
        clear(c, stream, PENDING_ABORT)?;
    }
    deal_with_rejection(c, stream, error)
}

pub(super) fn finish_in_flight_close(c: &mut Context<'_>, stream: RootId) -> Done {
    let request = get(c, stream, IN_FLIGHT_CLOSE)?;
    settle_undefined(c, request)?;
    clear(c, stream, IN_FLIGHT_CLOSE)?;
    if state(c, stream)? == State::Erroring {
        clear(c, stream, STORED_ERROR)?;
        let pending = get(c, stream, PENDING_ABORT)?;
        if !is_undefined(c, pending) {
            let promise = get(c, pending, PROMISE)?;
            settle_undefined(c, promise)?;
            clear(c, stream, PENDING_ABORT)?;
        }
    }
    set_state(c, stream, State::Closed)?;
    let writer = get(c, stream, WRITER)?;
    if !is_undefined(c, writer) {
        let writer = slots(c, writer)?;
        let closed = get(c, writer, CLOSED)?;
        settle_undefined(c, closed)?;
    }
    let closed = get(c, stream, CLOSED_PROMISE)?;
    settle_undefined(c, closed)
}

pub(super) fn finish_erroring(c: &mut Context<'_>, stream: RootId) -> Done {
    set_state(c, stream, State::Errored)?;
    let controller = get(c, stream, CONTROLLER)?;
    reset_queue(c, controller)?;
    let stored = get(c, stream, STORED_ERROR)?;
    let requests = get(c, stream, WRITE_REQUESTS)?;
    for request in list::drain(c, requests)? {
        fail(c, request, stored)?;
    }
    let pending = get(c, stream, PENDING_ABORT)?;
    if is_undefined(c, pending) {
        return reject_close_and_closed(c, stream);
    }
    clear(c, stream, PENDING_ABORT)?;
    let promise = get(c, pending, PROMISE)?;
    if flag(c, pending, WAS_ALREADY_ERRORING)? {
        fail(c, promise, stored)?;
        return reject_close_and_closed(c, stream);
    }
    let reason = get(c, pending, REASON)?;
    let result = run_algorithm(c, controller, ABORT, &[reason])?;
    clear_algorithms(c, controller)?;
    upon(
        c,
        result,
        Some(Member::AbortFulfilled),
        Some(Member::AbortRejected),
        &[stream, promise],
    )
    .map(drop)
}

pub(super) fn deal_with_rejection(c: &mut Context<'_>, stream: RootId, error: RootId) -> Done {
    if state(c, stream)? == State::Writable {
        return start_erroring(c, stream, error);
    }
    finish_erroring(c, stream)
}

pub(crate) fn close_queued_or_in_flight(
    c: &mut Context<'_>,
    stream: RootId,
) -> Result<bool, RootedError> {
    Ok(present(c, stream, CLOSE_REQUEST)? || present(c, stream, IN_FLIGHT_CLOSE)?)
}

/// `writableStreamDefaultWriterWrite(writer, chunk)`.
pub(crate) fn writer_write(c: &mut Context<'_>, writer: RootId, chunk: RootId) -> Outcome {
    let stream = get(c, writer, STREAM)?;
    let controller = get(c, stream, CONTROLLER)?;
    let chunk_size = chunk_size(c, controller, chunk)?;
    let current_stream = get(c, writer, STREAM)?;
    if !super::super::same(c, stream, current_stream)? {
        return rejected_with(c, WebError::InvalidState("Mismatched WritableStreams"));
    }
    let current = state(c, stream)?;
    if current == State::Errored {
        let error = get(c, stream, STORED_ERROR)?;
        return rejected(c, error);
    }
    if close_queued_or_in_flight(c, stream)? || current == State::Closed {
        return rejected_with(c, WebError::InvalidState("WritableStream is closed"));
    }
    if current == State::Erroring {
        let error = get(c, stream, STORED_ERROR)?;
        return rejected(c, error);
    }
    let promise = deferred(c)?;
    let requests = get(c, stream, WRITE_REQUESTS)?;
    list::push(c, requests, promise)?;
    controller_write(c, controller, chunk, chunk_size)?;
    Ok(promise)
}

/// `writableStreamDefaultWriterRelease(writer)`.
pub(crate) fn writer_release(c: &mut Context<'_>, writer: RootId) -> Done {
    let stream = get(c, writer, STREAM)?;
    let released = released_error(c, key::WRITER_RELEASED, "Writer has been released")?;
    ensure_ready_rejected(c, writer, released)?;
    ensure_closed_rejected(c, writer, released)?;
    clear(c, stream, WRITER)?;
    clear(c, writer, STREAM)
}

pub(super) fn writer_desired_size(c: &mut Context<'_>, writer: RootId) -> Outcome {
    let stream = get(c, writer, STREAM)?;
    match state(c, stream)? {
        State::Errored | State::Erroring => Ok(c.null()),
        State::Closed => Ok(c.number(0.0)),
        State::Writable => {
            let controller = get(c, stream, CONTROLLER)?;
            let size = desired_size(c, controller)?;
            Ok(c.number(size))
        }
    }
}

pub(super) fn ensure_ready_rejected(c: &mut Context<'_>, writer: RootId, error: RootId) -> Done {
    replace_rejected(c, writer, READY, error)
}

pub(super) fn ensure_closed_rejected(c: &mut Context<'_>, writer: RootId, error: RootId) -> Done {
    replace_rejected(c, writer, CLOSED, error)
}

/// Rejects the writer's pending promise `name`, or replaces a settled one with a rejection.
pub(super) fn replace_rejected(
    c: &mut Context<'_>,
    writer: RootId,
    name: &str,
    error: RootId,
) -> Done {
    let promise = get(c, writer, name)?;
    if is_pending(c, promise)? {
        fail(c, promise, error)?;
    } else {
        let promise = rejected(c, error)?;
        put(c, writer, name, promise)?;
    }
    let promise = get(c, writer, name)?;
    mark_handled(c, promise)
}

/// `writableStreamDefaultWriterCloseWithErrorPropagation(writer)`.
pub(crate) fn close_with_error_propagation(c: &mut Context<'_>, writer: RootId) -> Outcome {
    let stream = get(c, writer, STREAM)?;
    let current = state(c, stream)?;
    if close_queued_or_in_flight(c, stream)? || current == State::Closed {
        return resolved_undefined(c);
    }
    if current == State::Errored {
        let error = get(c, stream, STORED_ERROR)?;
        return rejected(c, error);
    }
    close(c, stream)
}

/// `writableStreamDefaultWriterClose(writer)`.
pub(crate) fn writer_close(c: &mut Context<'_>, writer: RootId) -> Outcome {
    let stream = get(c, writer, STREAM)?;
    close(c, stream)
}

/// The close and abort reactions: they settle the in-flight close and the pending abort.
pub(super) fn stream_reaction(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::CloseFulfilled => {
            let [stream] = captured(c)?;
            finish_in_flight_close(c, stream)?;
            Ok(c.undefined())
        }
        Member::CloseRejected => {
            let [stream] = captured(c)?;
            let error = arg(c, args, 0);
            finish_in_flight_close_with_error(c, stream, error)?;
            Ok(c.undefined())
        }
        Member::AbortFulfilled => {
            let [stream, promise] = captured(c)?;
            settle_undefined(c, promise)?;
            reject_close_and_closed(c, stream)?;
            Ok(c.undefined())
        }
        Member::Construct
        | Member::Locked
        | Member::Abort
        | Member::Close
        | Member::GetWriter
        | Member::Inspect
        | Member::IsErrored
        | Member::IsWritable
        | Member::WriterConstruct
        | Member::WriterClosed
        | Member::WriterDesiredSize
        | Member::WriterReady
        | Member::WriterAbort
        | Member::WriterClose
        | Member::WriterReleaseLock
        | Member::WriterWrite
        | Member::WriterInspect
        | Member::ControllerConstruct
        | Member::ControllerSignal
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::WriteFulfilled
        | Member::WriteRejected
        | Member::AbortRejected => {
            let [stream, promise] = captured(c)?;
            let error = arg(c, args, 0);
            fail(c, promise, error)?;
            reject_close_and_closed(c, stream)?;
            Ok(c.undefined())
        }
    }
}
