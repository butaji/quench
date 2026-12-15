//! The writable-stream state a message reports: `writableFinished`, `writableLength`, the
//! high-water mark, corking, and whether the head was sent or the message awaits `drain`.

use super::*;

/// The writable-state members: each reads the message's own state, or its socket's.
pub(super) fn writable_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::WritableFinished => writable_finished(c, this),
        Member::WritableObjectMode => Ok(c.boolean(false)),
        Member::WritableLength => writable_length(c, this),
        Member::WritableHighWaterMark => writable_high_water_mark(c, this),
        Member::WritableCorked => writable_corked(c, this),
        Member::HeadersSent => headers_sent(c, this),
        Member::WritableEnded => get(c, this, "finished"),
        Member::WritableNeedDrain => writable_need_drain(c, this),
        Member::Construct
        | Member::Errored
        | Member::Closed
        | Member::Connection
        | Member::SetConnection
        | Member::RenderHeaders
        | Member::Cork
        | Member::Uncork
        | Member::SetTimeout
        | Member::Destroy
        | Member::Send
        | Member::WriteRaw
        | Member::StoreHeader
        | Member::SetHeader
        | Member::SetHeaders
        | Member::AppendHeader
        | Member::GetHeader
        | Member::GetHeaderNames
        | Member::GetRawHeaderNames
        | Member::GetHeaders
        | Member::HasHeader
        | Member::RemoveHeader
        | Member::ImplicitHeader
        | Member::Write
        | Member::AddTrailers
        | Member::End
        | Member::Finish
        | Member::Flush
        | Member::FlushOutput
        | Member::FlushHeaders
        | Member::Pipe
        | Member::OnFinish
        | Member::EmitError
        | Member::UncorkSocket
        | Member::SocketSetTimeout
        | Member::SocketDestroy => header_member(c, this, args, member),
    }
}

/// Finished once the head and body are out and the socket has nothing buffered.
fn writable_finished(c: &mut Context<'_>, this: RootId) -> Outcome {
    let finished =
        truthy_member(c, this, "finished")? && number(c, this, "outputSize")? == 0.0 && {
            let socket = socket(c, this)?;
            is_nullish(c, socket) || number(c, socket, "writableLength")? == 0.0
        };
    Ok(c.boolean(finished))
}

/// The bytes buffered here plus those buffered on the socket.
fn writable_length(c: &mut Context<'_>, this: RootId) -> Outcome {
    let socket = socket(c, this)?;
    let buffered = if is_nullish(c, socket) {
        0.0
    } else {
        number(c, socket, "writableLength")?
    };
    let length = number(c, this, "outputSize")? + buffered;
    Ok(c.number(length))
}

fn writable_high_water_mark(c: &mut Context<'_>, this: RootId) -> Outcome {
    let socket = socket(c, this)?;
    if is_nullish(c, socket) {
        get_slot(c, this, Slot::HighWaterMark)
    } else {
        get(c, socket, "writableHighWaterMark")
    }
}

/// The corks held on the socket plus those held here before it was assigned.
fn writable_corked(c: &mut Context<'_>, this: RootId) -> Outcome {
    let socket = socket(c, this)?;
    let socket_corked = if is_nullish(c, socket) {
        0.0
    } else {
        number(c, socket, "writableCorked")?
    };
    let corked = corked(c, this)?;
    Ok(c.number(socket_corked + corked))
}

fn headers_sent(c: &mut Context<'_>, this: RootId) -> Outcome {
    let header = get(c, this, "_header")?;
    let sent = c.truthy_rooted(header)?;
    Ok(c.boolean(sent))
}

/// Whether a write returned `false` and `drain` is owed.
fn writable_need_drain(c: &mut Context<'_>, this: RootId) -> Outcome {
    let need = !truthy_member(c, this, "destroyed")? && !truthy_member(c, this, "finished")? && {
        let need = get_slot(c, this, Slot::NeedDrain)?;
        c.truthy_rooted(need)?
    };
    Ok(c.boolean(need))
}
