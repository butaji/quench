//! The `WritableStreamDefaultWriter` host members: construction, `ready`/`closed`,
//! `desiredSize` and the writer's methods, with their brand and detached-writer checks.

use super::stream::*;
use super::*;

pub(super) fn writer_of(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<Result<RootId, RootId>, RootedError> {
    match state_of(c, this, Brand::Writer)? {
        Some(writer) => Ok(Ok(writer)),
        None => Ok(Err(rejected_with(
            c,
            WebError::InvalidThis(Brand::Writer.name()),
        )?)),
    }
}

/// The writer's stream, or the rejection a detached writer's methods return.
pub(super) fn bound_writer(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<Result<RootId, RootId>, RootedError> {
    let writer = match writer_of(c, this)? {
        Ok(writer) => writer,
        Err(rejection) => return Ok(Err(rejection)),
    };
    let stream = get(c, writer, STREAM)?;
    if is_undefined(c, stream) {
        return Ok(Err(rejected_with(
            c,
            WebError::InvalidState("Writer is not bound to a WritableStream"),
        )?));
    }
    Ok(Ok(writer))
}

/// The writer's stream, which a writer released from its stream lacks.
pub(super) fn bound_stream(c: &mut Context<'_>, writer: RootId) -> Result<RootId, RootedError> {
    let stream = get(c, writer, STREAM)?;
    if is_undefined(c, stream) {
        return Err(throw(
            c,
            WebError::InvalidState("Writer is not bound to a WritableStream"),
        ));
    }
    Ok(stream)
}

/// The `WritableStreamDefaultWriter` host members; `WriterInspect` is the group's last arm.
pub(super) fn writer_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::WriterConstruct => construct_writer(c, this, args),
        Member::WriterClosed | Member::WriterReady => writer_settled(c, this, member),
        Member::WriterDesiredSize => writer_desired_size_getter(c, this),
        Member::WriterAbort => writer_abort_method(c, this, args),
        Member::WriterClose => writer_close_method(c, this),
        Member::WriterReleaseLock => writer_release_method(c, this),
        Member::WriterWrite => writer_write_method(c, this, args),
        Member::Construct
        | Member::Locked
        | Member::Abort
        | Member::Close
        | Member::GetWriter
        | Member::Inspect
        | Member::IsErrored
        | Member::IsWritable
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
        | Member::CloseFulfilled
        | Member::CloseRejected
        | Member::AbortFulfilled
        | Member::AbortRejected => writer_inspect(c, this, args),
    }
}

pub(super) fn construct_writer(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, Brand::Writer.name(), None)?;
    let stream = arg(c, args, 0);
    let Some(stream) = state_of(c, stream, Brand::WritableStream)? else {
        return Err(throw(
            c,
            WebError::ArgType("stream", "WritableStream", stream),
        ));
    };
    initialize_writer(c, this, stream)?;
    Ok(c.undefined())
}

/// `ready` and `closed`: the writer's promise of that name, or the rejection of a detached writer.
pub(super) fn writer_settled(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    match writer_of(c, this)? {
        Ok(writer) => get(
            c,
            writer,
            if member == Member::WriterClosed {
                CLOSED
            } else {
                READY
            },
        ),
        Err(rejection) => Ok(rejection),
    }
}

pub(super) fn writer_desired_size_getter(c: &mut Context<'_>, this: RootId) -> Outcome {
    let writer = this_state(c, this, Brand::Writer)?;
    bound_stream(c, writer)?;
    writer_desired_size(c, writer)
}

pub(super) fn writer_abort_method(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match bound_writer(c, this)? {
        Ok(writer) => {
            let stream = get(c, writer, STREAM)?;
            let reason = arg(c, args, 0);
            abort(c, stream, reason)
        }
        Err(rejection) => Ok(rejection),
    }
}

pub(super) fn writer_close_method(c: &mut Context<'_>, this: RootId) -> Outcome {
    match bound_writer(c, this)? {
        Ok(writer) => {
            let stream = get(c, writer, STREAM)?;
            if close_queued_or_in_flight(c, stream)? {
                return rejected_with(c, WebError::InvalidState("Failure to close WritableStream"));
            }
            writer_close(c, writer)
        }
        Err(rejection) => Ok(rejection),
    }
}

pub(super) fn writer_release_method(c: &mut Context<'_>, this: RootId) -> Outcome {
    let writer = this_state(c, this, Brand::Writer)?;
    let stream = get(c, writer, STREAM)?;
    if !is_undefined(c, stream) {
        writer_release(c, writer)?;
    }
    Ok(c.undefined())
}

pub(super) fn writer_write_method(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match bound_writer(c, this)? {
        Ok(writer) => {
            let chunk = arg(c, args, 0);
            writer_write(c, writer, chunk)
        }
        Err(rejection) => Ok(rejection),
    }
}

pub(super) fn writer_inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let writer = this_state(c, this, Brand::Writer)?;
    let stream = bound_stream(c, writer)?;
    let stream_object = get(c, stream, SELF)?;
    let desired = writer_desired_size(c, writer)?;
    let closed = get(c, writer, CLOSED)?;
    let ready = get(c, writer, READY)?;
    let data = literal(
        c,
        &["stream", "close", "ready", "desiredSize"],
        &[stream_object, closed, ready, desired],
    )?;
    custom_inspect(c, this, Brand::Writer.name(), data, args)
}
