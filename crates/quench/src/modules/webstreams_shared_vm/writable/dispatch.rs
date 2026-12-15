//! The writable family's host member dispatch: routes each member to the group that
//! implements it, and holds the `WritableStream` members.

use super::controller::*;
use super::stream::*;
use super::writer_members::*;
use super::*;

/// Runs the host member the current call names on `this`, with `args`; each member belongs
/// to exactly one group.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match current::<Member>(c)?.route() {
        WritableRoute::Stream(member) => stream_member(c, this, args, member),
        WritableRoute::Writer(member) => writer_member(c, this, args, member),
        WritableRoute::Controller(member) => controller_member(c, this, args, member),
        WritableRoute::ControllerReaction(member) => controller_reaction(c, args, member),
        WritableRoute::StreamReaction(member) => stream_reaction(c, args, member),
    }
}

/// The `WritableStream` members.
fn stream_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: StreamMember,
) -> Outcome {
    match member {
        StreamMember::Construct => {
            crate::modules::util_shared_vm::require_new(c, Brand::WritableStream.name(), None)?;
            construct(c, this, args)
        }
        StreamMember::Locked => {
            let stream = this_state(c, this, Brand::WritableStream)?;
            let locked = is_locked(c, stream)?;
            Ok(c.boolean(locked))
        }
        StreamMember::Abort | StreamMember::Close => stream_settle(c, this, args, member),
        StreamMember::GetWriter => {
            let stream = this_state(c, this, Brand::WritableStream)?;
            let writer = writer(c, stream)?;
            get(c, writer, SELF)
        }
        StreamMember::Inspect => stream_inspect(c, this, args),
        StreamMember::IsErrored | StreamMember::IsWritable => stream_state_is(c, this, member),
    }
}

/// `WritableStream#abort` and `#close`: rejected while the stream is locked or closing.
fn stream_settle(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: StreamMember,
) -> Outcome {
    let Some(stream) = state_of(c, this, Brand::WritableStream)? else {
        return rejected_with(c, WebError::InvalidThis(Brand::WritableStream.name()));
    };
    if is_locked(c, stream)? {
        return rejected_with(c, WebError::InvalidState("WritableStream is locked"));
    }
    if member == StreamMember::Abort {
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
fn stream_state_is(c: &mut Context<'_>, this: RootId, member: StreamMember) -> Outcome {
    let stream = slots(c, this)?;
    let wanted = if member == StreamMember::IsErrored {
        State::Errored
    } else {
        State::Writable
    };
    let value = state(c, stream)? == wanted;
    Ok(c.boolean(value))
}
