//! Closing and destroying a stream: RST_STREAM policy, the `close` and `destroy` paths, and
//! the stream's end-of-life bookkeeping.

use super::state::{closed, destroyed, drive, is_server, live, pending, with_connection};
use super::*;

/// `closeStream(stream, code, rstStreamStatus)`.
fn close_stream(
    c: &mut Context<'_>,
    stream: RootId,
    code: u32,
    policy: RstPolicy,
) -> Result<(), RootedError> {
    set_flag(c, stream, stream_flags::CLOSED, true)?;
    put_slot_number(c, stream, Slot::RstCode, f64::from(code))?;
    let zero = c.number(0.0);
    call_method(c, stream, "setTimeout", &[zero])?;
    let timeout = c.string_rooted("timeout");
    call_method(c, stream, "removeAllListeners", &[timeout])?;
    let writable_state = get(c, stream, "_writableState")?;
    let ending = truthy_member(c, writable_state, "ending")?;
    if !ending {
        if !has_flag(c, stream, stream_flags::ABORTED)? {
            set_flag(c, stream, stream_flags::ABORTED, true)?;
            emit(c, stream, "aborted", &[])?;
        }
        call_method(c, stream, "end", &[])?;
    }
    if policy != RstPolicy::None {
        let finished = truthy_member(c, stream, "writableFinished")?;
        if !ending || finished || code != ErrorCode::NoError as u32 || policy == RstPolicy::Force {
            finish_close(c, stream, code)?;
        } else {
            let code = c.number(f64::from(code));
            let finish = closure(c, Member::FinishClose, &[stream, code])?;
            once(c, stream, "finish", finish)?;
        }
    }
    Ok(())
}

/// `stream.close(code, callback)`.
pub(super) fn user_close(
    c: &mut Context<'_>,
    stream: RootId,
    code: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let code = if is_undefined(c, code) {
        c.number(f64::from(ErrorCode::NoError as u32))
    } else {
        code
    };
    validate_integer(c, code, "code", 0.0, MAX_INT)?;
    if !is_undefined(c, callback) {
        validate_function(c, callback, "callback")?;
    }
    if closed(c, stream)? {
        return Ok(());
    }
    if !is_undefined(c, callback) {
        once(c, stream, "close", callback)?;
    }
    let code = c.to_number(code)? as u32;
    close_stream(c, stream, code, RstPolicy::Submit)
}

/// `finishCloseStream(code)`.
pub(super) fn finish_close(
    c: &mut Context<'_>,
    stream: RootId,
    code: u32,
) -> Result<(), RootedError> {
    if pending(c, stream)? {
        let null = c.null();
        call_method(c, stream, "push", &[null])?;
        let code = c.number(f64::from(code));
        let submit = closure(c, Member::SubmitRst, &[stream, code])?;
        return once(c, stream, "ready", submit);
    }
    submit_rst(c, stream, code)
}

pub(super) fn submit_rst(
    c: &mut Context<'_>,
    stream: RootId,
    code: u32,
) -> Result<(), RootedError> {
    let Some((session, _)) = live(c, stream)? else {
        return Ok(());
    };
    with_connection(c, stream, |connection, id| connection.rst_stream(id, code))?;
    session::drive(c, session)
}

/// `onStreamClose(code, peerReset)`.
pub(in super::super) fn on_close(
    c: &mut Context<'_>,
    stream: RootId,
    code: u32,
    peer_reset: bool,
) -> Result<(), RootedError> {
    if destroyed(c, stream)? {
        return Ok(());
    }
    if !closed(c, stream)? {
        close_stream(c, stream, code, RstPolicy::None)?;
    }
    if !truthy_member(c, stream, "readable")? || code != ErrorCode::NoError as u32 {
        return call_method(c, stream, "destroy", &[]).map(drop);
    }
    let on_end = if peer_reset {
        get(c, stream, "destroy")?
    } else {
        class(c, Class::StreamMaybeDestroy)?
    };
    on(c, stream, "end", on_end)?;
    let null = c.null();
    call_method(c, stream, "push", &[null])?;
    let flowing = get(c, stream, "readableFlowing")?;
    if is_server(c, stream)? && !slot_truthy(c, stream, Slot::DidRead)? && is_null(c, flowing) {
        call_method(c, stream, "resume", &[])?;
    } else {
        let zero = c.number(0.0);
        call_method(c, stream, "read", &[zero])?;
    }
    Ok(())
}

/// The code of the session that owns a destroyed stream: its GOAWAY code, else its destroy
/// code, and zero without a session.
fn owner_code(c: &mut Context<'_>, session: RootId, has_session: bool) -> Result<u32, RootedError> {
    let code = if has_session {
        let goaway = get_slot(c, session, Slot::GoawayCode)?;
        if c.truthy_rooted(goaway)? {
            goaway
        } else {
            get_slot(c, session, Slot::DestroyCode)?
        }
    } else {
        c.number(0.0)
    };
    Ok(c.rooted_value(code)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0) as u32)
}

/// The code a destroyed stream closes with: its reset code once closed, else the session's
/// code, overridden by the kind of the error that destroyed it.
fn destroy_code(
    c: &mut Context<'_>,
    stream: RootId,
    error: RootId,
    session_code: u32,
) -> Result<u32, RootedError> {
    let code = if closed(c, stream)? {
        slot_number(c, stream, Slot::RstCode)? as u32
    } else {
        session_code
    };
    if is_nullish(c, error) {
        return Ok(code);
    }
    Ok(if session_code != 0 {
        session_code
    } else if is_abort_error(c, error)? {
        ErrorCode::Cancel as u32
    } else {
        ErrorCode::InternalError as u32
    })
}

/// The error a stream destroyed with an unexpected code reports, unless one was given.
fn close_error(c: &mut Context<'_>, code: u32, error: RootId) -> Result<RootId, RootedError> {
    if !is_nullish(c, error)
        || code == ErrorCode::NoError as u32
        || code == ErrorCode::Cancel as u32
    {
        return Ok(error);
    }
    let name = ErrorCode::name_of(code).map_or_else(|| code.to_string(), str::to_owned);
    Fault::StreamError.error(c, &[&name])
}

/// `_destroy(err, callback)`.
pub(super) fn destroy_stream(
    c: &mut Context<'_>,
    stream: RootId,
    error: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let session = get_slot(c, stream, Slot::Session)?;
    let has_session = c.is_object_rooted(session)?;
    let session_code = owner_code(c, session, has_session)?;
    let code = destroy_code(c, stream, error, session_code)?;
    let has_handle = live(c, stream)?.is_some();
    if !closed(c, stream)? {
        let policy = if has_handle {
            RstPolicy::Force
        } else {
            RstPolicy::None
        };
        close_stream(c, stream, code, policy)?;
    }
    let null = c.null();
    call_method(c, stream, "push", &[null])?;
    release_handle(c, stream)?;
    let error = close_error(c, code, error)?;
    let undefined = c.undefined();
    put_slot(c, stream, Slot::Session, undefined)?;
    put_slot(c, stream, Slot::Handle, undefined)?;
    if has_session {
        let later = session::maybe_destroy_closure(c, session)?;
        set_immediate(c, later, &[])?;
    }
    let error = if is_nullish(c, error) {
        undefined
    } else {
        error
    };
    c.call_rooted(callback, undefined, &[error]).map(drop)
}

fn is_abort_error(c: &mut Context<'_>, error: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(error)? {
        return Ok(false);
    }
    let name = get(c, error, "name")?;
    Ok(c.string_text(name)?.as_deref() == Some("AbortError"))
}

/// `handle.destroy()`: forget the stream's host side.
fn release_handle(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let Some(key) = handle_of(c, stream)? else {
        return Ok(());
    };
    let released = with_state(c, |state| {
        let handle = state.streams.remove(&key)?;
        if let Some(session) = state.sessions.get_mut(&handle.session) {
            session.pending.retain(|pending| *pending != key);
            if let Some(id) = handle.id {
                session.streams.remove(&id);
            }
        }
        Some(handle)
    });
    if let Some(handle) = released {
        c.release_root(handle.object);
        for (callback, _) in handle.writes {
            c.release_root(callback);
        }
    }
    Ok(())
}

/// `stream[kMaybeDestroy](code)`.
pub(super) fn maybe_destroy(
    c: &mut Context<'_>,
    stream: RootId,
    code: u32,
) -> Result<(), RootedError> {
    if code != ErrorCode::NoError as u32 {
        return call_method(c, stream, "destroy", &[]).map(drop);
    }
    if !truthy_member(c, stream, "writableFinished")? {
        return Ok(());
    }
    if !truthy_member(c, stream, "readable")? && closed(c, stream)? {
        return call_method(c, stream, "destroy", &[]).map(drop);
    }
    let flowing = get(c, stream, "readableFlowing")?;
    if has_flag(c, stream, stream_flags::HEADERS_SENT)?
        && is_server(c, stream)?
        && !has_flag(c, stream, stream_flags::HAS_TRAILERS)?
        && !slot_truthy(c, stream, Slot::DidRead)?
        && is_null(c, flowing)
    {
        let close = closure(c, Member::CallStreamClose, &[stream])?;
        set_immediate(c, close, &[])?;
    }
    Ok(())
}
