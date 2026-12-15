//! The writable family's host member dispatch: routes each member to the group that
//! implements it, and holds the `WritableStream` members.

use super::controller::*;
use super::stream::*;
use super::writer_members::*;
use super::*;

/// Runs the host member the current call names on `this`, with `args`; each member belongs
/// to exactly one group.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    match member {
        Member::Construct
        | Member::Locked
        | Member::Abort
        | Member::Close
        | Member::GetWriter
        | Member::Inspect
        | Member::IsErrored
        | Member::IsWritable => stream_member(c, this, args, member),
        Member::WriterConstruct
        | Member::WriterClosed
        | Member::WriterReady
        | Member::WriterDesiredSize
        | Member::WriterAbort
        | Member::WriterClose
        | Member::WriterReleaseLock
        | Member::WriterWrite
        | Member::WriterInspect => writer_member(c, this, args, member),
        Member::ControllerConstruct
        | Member::ControllerSignal
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop => controller_member(c, this, args, member),
        Member::StartFulfilled
        | Member::StartRejected
        | Member::WriteFulfilled
        | Member::WriteRejected => controller_reaction(c, args, member),
        Member::CloseFulfilled
        | Member::CloseRejected
        | Member::AbortFulfilled
        | Member::AbortRejected => stream_reaction(c, args, member),
    }
}

/// The `WritableStream` members; `IsWritable` and `IsErrored` are the group's last arm.
fn stream_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::Construct => {
            crate::modules::util_shared_vm::require_new(c, Brand::WritableStream.name(), None)?;
            construct(c, this, args)
        }
        Member::Locked => {
            let stream = this_state(c, this, Brand::WritableStream)?;
            let locked = is_locked(c, stream)?;
            Ok(c.boolean(locked))
        }
        Member::Abort | Member::Close => stream_settle(c, this, args, member),
        Member::GetWriter => {
            let stream = this_state(c, this, Brand::WritableStream)?;
            let writer = writer(c, stream)?;
            get(c, writer, SELF)
        }
        Member::Inspect => stream_inspect(c, this, args),
        Member::IsErrored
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
        | Member::CloseFulfilled
        | Member::CloseRejected
        | Member::AbortFulfilled
        | Member::AbortRejected => stream_state_is(c, this, member),
    }
}

/// `WritableStream#abort` and `#close`: rejected while the stream is locked or closing.
fn stream_settle(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    let Some(stream) = state_of(c, this, Brand::WritableStream)? else {
        return rejected_with(c, WebError::InvalidThis(Brand::WritableStream.name()));
    };
    if is_locked(c, stream)? {
        return rejected_with(c, WebError::InvalidState("WritableStream is locked"));
    }
    if member == Member::Abort {
        let reason = arg(c, args, 0);
        return abort(c, stream, reason);
    }
    if close_queued_or_in_flight(c, stream)? {
        return rejected_with(c, WebError::InvalidState("Failure closing WritableStream"));
    }
    close(c, stream)
}

fn stream_inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let stream = this_state(c, this, Brand::WritableStream)?;
    let locked = is_locked(c, stream)?;
    let locked = c.boolean(locked);
    let state = state(c, stream)?.name();
    let state = c.string_rooted(state);
    let data = literal(c, &["locked", "state"], &[locked, state])?;
    custom_inspect(c, this, Brand::WritableStream.name(), data, args)
}

/// `IsErrored` and `IsWritable`: whether the stream is in the state the member names.
fn stream_state_is(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    let stream = slots(c, this)?;
    let wanted = if member == Member::IsErrored {
        State::Errored
    } else {
        State::Writable
    };
    let value = state(c, stream)? == wanted;
    Ok(c.boolean(value))
}
