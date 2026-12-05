//! Closing a session: `destroy` and `close`, the teardown of its connection and streams, the
//! release of its host side, and the events that end it.

use super::delivery::write_socket;
use super::events::settings_answered;
use super::*;

/// `session.destroy(error = NGHTTP2_NO_ERROR, code)`.
pub(super) fn destroy(
    c: &mut Context<'_>,
    session: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    if destroyed(c, session)? {
        return Ok(());
    }
    let undefined = c.undefined();
    let mut error = args.first().copied().unwrap_or(undefined);
    let mut code = args.get(1).copied().unwrap_or(undefined);
    if is_undefined(c, error) {
        error = c.number(f64::from(ErrorCode::NoError as u32));
    }
    if let Some(number) = c.rooted_value(error).and_then(|value| value.as_number()) {
        code = error;
        error = if number != f64::from(ErrorCode::NoError as u32) {
            Fault::SessionError.error(c, &[&number_text(number)])?
        } else {
            undefined
        };
    }
    if is_undefined(c, code) && !is_nullish(c, error) {
        code = c.number(f64::from(ErrorCode::InternalError as u32));
    }
    close_session(c, session, code, error)
}

/// `closeSession(session, code, error)`.
pub(super) fn close_session(
    c: &mut Context<'_>,
    session: RootId,
    code: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    set_flag(c, session, session_flags::DESTROYED, true)?;
    put_slot(c, session, Slot::DestroyCode, code)?;
    let zero = c.number(0.0);
    call_method(c, session, "setTimeout", &[zero])?;
    let timeout = c.string_rooted("timeout");
    call_method(c, session, "removeAllListeners", &[timeout])?;
    flush_submitted(c, session)?;
    cancel_streams(c, session, error)?;
    let socket = get_slot(c, session, Slot::Socket)?;
    let Some(key) = handle_of(c, session)? else {
        return finish_close(c, session, error);
    };
    terminate_connection(c, session, key, socket, code)?;
    finish_close(c, session, error)
}

/// What was submitted goes out before the streams' resets, which the terminating GOAWAY then
/// supersedes.
fn flush_submitted(c: &mut Context<'_>, session: RootId) -> Result<(), RootedError> {
    if let Some(key) = handle_of(c, session)? {
        let pending = with_state(c, |state| {
            let handle = state.sessions.get_mut(&key)?;
            Some((handle.connection.as_mut()?.take_output(), handle.socket))
        });
        if let Some((output, socket)) = pending {
            write_socket(c, socket, output)?;
        }
    }
    Ok(())
}

/// Destroy the session's streams with its error; the pending ones with a cancellation of it.
fn cancel_streams(c: &mut Context<'_>, session: RootId, error: RootId) -> Result<(), RootedError> {
    let (open, pending) = stream_objects(c, session)?;
    if !open.is_empty() || !pending.is_empty() {
        let cancel = stream_cancel(c, error)?;
        for stream in pending {
            call_method(c, stream, "destroy", &[cancel])?;
        }
        for stream in open {
            call_method(c, stream, "destroy", &[error])?;
        }
    }
    Ok(())
}

/// Terminate the connection with `code` unless the socket is gone, write its last output and
/// cancel the ping and settings callbacks it still holds.
fn terminate_connection(
    c: &mut Context<'_>,
    session: RootId,
    key: u64,
    socket: RootId,
    code: RootId,
) -> Result<(), RootedError> {
    let wire_code = c
        .rooted_value(code)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0) as u32;
    let socket_destroyed = c.is_object_rooted(socket)? && truthy_member(c, socket, "destroyed")?;
    let teardown = with_state(c, |state| {
        let handle = state.sessions.get_mut(&key)?;
        let mut connection = handle.connection.take()?;
        if !socket_destroyed {
            connection.terminate(wire_code);
        }
        Some((
            connection.take_output(),
            std::mem::take(&mut handle.ping_callbacks),
            std::mem::take(&mut handle.settings_callbacks),
        ))
    });
    if let Some((output, pings, settings)) = teardown {
        write_socket(c, socket, output)?;
        for callback in pings {
            let callback = release_to_local(c, callback);
            let cancelled = closure(c, Member::PingCancelled, &[callback])?;
            set_immediate(c, cancelled, &[])?;
        }
        for callback in settings {
            let callback = release_to_local(c, callback);
            settings_answered(c, session, Some(callback), None)?;
        }
    }
    Ok(())
}

/// `new ERR_HTTP2_STREAM_CANCEL(error)`.
fn stream_cancel(c: &mut Context<'_>, error: RootId) -> Outcome {
    if !c.truthy_rooted(error)? {
        return Fault::StreamCancel.error(c, &[""]);
    }
    let message = get(c, error, "message")?;
    let suffix = match c.string_text(message)? {
        Some(message) => format!(" (caused by: {message})"),
        None => String::new(),
    };
    let cancel = Fault::StreamCancel.error(c, &[&suffix])?;
    put(c, cancel, "cause", error)?;
    Ok(cancel)
}

/// `finishSessionClose(session, error)`, after `cleanupSession`.
fn finish_close(c: &mut Context<'_>, session: RootId, error: RootId) -> Result<(), RootedError> {
    let socket = get_slot(c, session, Slot::Socket)?;
    cleanup(c, session, socket)?;
    let emit_close = closure(c, Member::EmitClose, &[session, error])?;
    if c.is_object_rooted(socket)? && !truthy_member(c, socket, "destroyed")? {
        on(c, socket, "close", emit_close)?;
        if closed(c, session)? {
            call_method(c, socket, "resume", &[])?;
        }
        let ended = closure(c, Member::SocketEnded, &[session, socket, error])?;
        call_method(c, socket, "end", &[ended])?;
        Ok(())
    } else {
        next_tick(c, emit_close, &[])
    }
}

/// `cleanupSession(session)`: unbind the socket and release the session's host side.
fn cleanup(c: &mut Context<'_>, session: RootId, socket: RootId) -> Result<(), RootedError> {
    let undefined = c.undefined();
    put_slot(c, session, Slot::Socket, undefined)?;
    let key = handle_of(c, session)?;
    put_slot(c, session, Slot::Handle, undefined)?;
    if c.is_object_rooted(socket)? {
        put_slot(c, socket, Slot::BoundSession, undefined)?;
        put_slot(c, socket, Slot::Server, undefined)?;
    }
    let server = get_slot(c, session, Slot::Server)?;
    if c.is_object_rooted(server)? {
        let sessions = get_slot(c, server, Slot::Sessions)?;
        call_method(c, sessions, "delete", &[session])?;
    }
    let Some(key) = key else { return Ok(()) };
    let released = with_state(c, |state| state.sessions.remove(&key));
    if let Some(handle) = released {
        let SessionHandle {
            object,
            socket,
            ping_callbacks,
            settings_callbacks,
            ..
        } = handle;
        for root in [object, socket]
            .into_iter()
            .chain(ping_callbacks)
            .chain(settings_callbacks)
        {
            c.release_root(root);
        }
    }
    Ok(())
}

/// `session.close(callback)`.
pub(super) fn close(
    c: &mut Context<'_>,
    session: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if closed(c, session)? || destroyed(c, session)? {
        return Ok(());
    }
    set_flag(c, session, session_flags::CLOSED, true)?;
    if c.is_callable_rooted(callback)? {
        once(c, session, "close", callback)?;
    }
    call_method(c, session, "goaway", &[])?;
    let undefined = c.undefined();
    maybe_destroy(c, session, undefined)
}

/// `Member::CaptureRejection`: a rejected listener destroys the stream it names, else the session.
pub(super) fn capture_rejection(c: &mut Context<'_>, this: RootId, args: Arguments<'_>) -> Outcome {
    let (error, event) = (args.at(0), args.at(1));
    let target = if c.string_text(event)?.as_deref() == Some("stream") {
        args.at(REJECTION_STREAM)
    } else {
        this
    };
    call_method(c, target, "destroy", &[error])?;
    Ok(args.undefined)
}

/// `() => session[kMaybeDestroy]()`, as a stream's destruction defers it.
pub(in super::super) fn maybe_destroy_closure(c: &mut Context<'_>, session: RootId) -> Outcome {
    closure(c, Member::MaybeDestroy, &[session])
}

/// `session[kMaybeDestroy](error)`.
pub(super) fn maybe_destroy(
    c: &mut Context<'_>,
    session: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if is_nullish(c, error) {
        let (open, pending) = stream_objects(c, session)?;
        let pending_data = with_connection(c, session, |connection| connection.has_pending_data())?
            .unwrap_or(false);
        if !closed(c, session)? || !open.is_empty() || !pending.is_empty() || pending_data {
            return Ok(());
        }
    }
    let args: Vec<RootId> = if is_nullish(c, error) {
        Vec::new()
    } else {
        vec![error]
    };
    call_method(c, session, "destroy", &args).map(drop)
}

/// `Member::SocketEnded`: once the socket ends, it is destroyed on the next immediate, unless the
/// session already closed.
pub(super) fn socket_ended(
    c: &mut Context<'_>,
    session: RootId,
    socket: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if !closed(c, session)? {
        let destroy = closure(c, Member::DestroySocket, &[socket, error])?;
        set_immediate(c, destroy, &[])?;
    }
    Ok(())
}

/// `Member::EmitClose`: the session's `error` event when it has one, then its `close`.
pub(super) fn emit_close(
    c: &mut Context<'_>,
    session: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(error)? {
        emit(c, session, "error", &[error])?;
    }
    emit(c, session, "close", &[])?;
    Ok(())
}
