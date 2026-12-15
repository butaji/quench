//! The continuations a message schedules: `finish`, the error emitted after a failed end, and
//! the socket's uncork, timeout and destroy hand-offs captured when the message was not yet
//! assigned a socket.

use super::*;

/// The continuation members: each reads the values it captured, or its call's arguments.
pub(super) fn callback_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::OnFinish => on_finish(c),
        Member::EmitError => emit_error(c),
        Member::UncorkSocket => uncork_socket(c),
        Member::SocketSetTimeout => socket_set_timeout(c, args),
        Member::SocketDestroy => socket_destroy(c, args),
        Member::Construct
        | Member::Errored
        | Member::Closed
        | Member::WritableFinished
        | Member::WritableObjectMode
        | Member::WritableLength
        | Member::WritableHighWaterMark
        | Member::WritableCorked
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
        | Member::HeadersSent
        | Member::WritableEnded
        | Member::WritableNeedDrain
        | Member::Write
        | Member::AddTrailers
        | Member::End
        | Member::Finish
        | Member::Flush
        | Member::FlushOutput
        | Member::FlushHeaders
        | Member::Pipe => Ok(c.undefined()),
    }
}

/// `onFinish(message)`: `finish` unless the socket errored.
fn on_finish(c: &mut Context<'_>) -> Outcome {
    let [message] = captured(c)?;
    let socket = socket(c, message)?;
    if !is_nullish(c, socket) && truthy_member(c, socket, "_hadError")? {
        return Ok(c.undefined());
    }
    emit(c, message, "finish", &[])?;
    Ok(c.undefined())
}

/// `emitErrorNt(message, err, callback)`: `callback(err)`, then `error` unless destroyed.
fn emit_error(c: &mut Context<'_>) -> Outcome {
    let [message, error, callback] = captured(c)?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])?;
    if !truthy_member(c, message, "destroyed")? {
        emit(c, message, "error", &[error])?;
    }
    Ok(c.undefined())
}

/// `connectionCorkNT(socket)`.
fn uncork_socket(c: &mut Context<'_>) -> Outcome {
    let [socket] = captured(c)?;
    call_method(c, socket, "uncork", &[])?;
    Ok(c.undefined())
}

/// `socket.setTimeout(msecs)` once the socket is assigned.
fn socket_set_timeout(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [msecs] = captured(c)?;
    let socket = arg(c, args, 0);
    call_method(c, socket, "setTimeout", &[msecs])?;
    Ok(c.undefined())
}

/// `socket.destroy(error)` once the socket is assigned.
fn socket_destroy(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [error] = captured(c)?;
    let socket = arg(c, args, 0);
    call_method(c, socket, "destroy", &[error])?;
    Ok(c.undefined())
}
