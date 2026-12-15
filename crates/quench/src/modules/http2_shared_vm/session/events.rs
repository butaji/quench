//! Connection events, each delivered to its stream or to the session as Node's callbacks expect.

use super::*;

/// Deliver one connection event: a stream's to the stream, the session's to the session.
pub(super) fn dispatch(
    c: &mut Context<'_>,
    session: RootId,
    event: Event,
) -> Result<(), RootedError> {
    if destroyed(c, session)?
        && !matches!(event, Event::StreamClosed { .. } | Event::WriteDone { .. })
    {
        return Ok(());
    }
    match event {
        Event::Headers {
            stream,
            category,
            flags,
            fields,
        } => on_headers(c, session, stream, category, flags, &fields),
        Event::Data { stream, bytes, end } => with_stream(c, session, stream, |c, object| {
            on_data(c, object, bytes, end)
        }),
        Event::StreamClosed {
            stream,
            code,
            peer_reset,
        } => with_stream(c, session, stream, |c, object| {
            stream::on_close(c, object, code, peer_reset)
        }),
        Event::WriteDone { stream } => with_stream(c, session, stream, stream::write_done),
        Event::WantTrailers { stream } => with_stream(c, session, stream, stream::on_trailers),
        Event::RemoteSettings => session_event(c, session, SessionEvent::RemoteSettings),
        Event::SettingsAck { duration } => {
            session_event(c, session, SessionEvent::SettingsAck { duration })
        }
        Event::Ping { payload } => session_event(c, session, SessionEvent::Ping { payload }),
        Event::PingAck { payload, duration } => {
            session_event(c, session, SessionEvent::PingAck { payload, duration })
        }
        Event::Goaway {
            code,
            last_stream,
            data,
        } => session_event(
            c,
            session,
            SessionEvent::Goaway {
                code,
                last_stream,
                data,
            },
        ),
        Event::AltSvc {
            stream,
            origin,
            value,
        } => session_event(
            c,
            session,
            SessionEvent::AltSvc {
                stream,
                origin,
                value,
            },
        ),
        Event::Origin { origins } => session_event(c, session, SessionEvent::Origin { origins }),
        Event::ConnectionError { code } => {
            session_event(c, session, SessionEvent::ConnectionError { code })
        }
    }
}

/// The connection events the session itself handles, with their payloads.
enum SessionEvent {
    RemoteSettings,
    SettingsAck {
        duration: f64,
    },
    Ping {
        payload: [u8; frame::PING_LENGTH],
    },
    PingAck {
        payload: [u8; frame::PING_LENGTH],
        duration: f64,
    },
    Goaway {
        code: u32,
        last_stream: u32,
        data: Vec<u8>,
    },
    AltSvc {
        stream: u32,
        origin: Vec<u8>,
        value: Vec<u8>,
    },
    Origin {
        origins: Vec<Vec<u8>>,
    },
    ConnectionError {
        code: u32,
    },
}

/// Run `deliver` on a stream's object, when the stream is live.
fn with_stream(
    c: &mut Context<'_>,
    session: RootId,
    stream: u32,
    deliver: impl FnOnce(&mut Context<'_>, RootId) -> Result<(), RootedError>,
) -> Result<(), RootedError> {
    match stream_object(c, session, stream)? {
        Some(object) => deliver(c, object),
        None => Ok(()),
    }
}

/// A stream's data: the chunk is pushed, then the end of the stream's readable side.
fn on_data(
    c: &mut Context<'_>,
    object: RootId,
    bytes: Vec<u8>,
    end: bool,
) -> Result<(), RootedError> {
    if stream::destroyed(c, object)? {
        return Ok(());
    }
    stream::update_timer(c, object)?;
    if !bytes.is_empty() {
        let chunk = buffer(c, bytes)?;
        call_method(c, object, "push", &[chunk])?;
    }
    if end {
        let null = c.null();
        call_method(c, object, "push", &[null])?;
    }
    Ok(())
}

/// `onSessionHeaders(handle, id, cat, flags, headers, sensitiveHeaders)`: a header block for a
/// stream the session knows, or for a new one it opens.
fn on_headers(
    c: &mut Context<'_>,
    session: RootId,
    id: u32,
    category: Category,
    flags: u8,
    fields: &[Field],
) -> Result<(), RootedError> {
    update_timer(c, session)?;
    let end_of_stream = flags & flags::END_STREAM != 0;
    let (object, raw) = headers::received(c, fields)?;
    let flags_value = c.number(f64::from(flags));
    let stream = match stream_object(c, session, id)? {
        Some(stream) => {
            emit_response(c, stream, category, end_of_stream, object, flags_value, raw)?;
            stream
        }
        None => {
            if closed(c, session)? {
                with_connection(c, session, |connection| {
                    connection.rst_stream(id, ErrorCode::RefusedStream as u32)
                })?;
                return Ok(());
            }
            let stream = open_stream(c, session, id, object, end_of_stream)?;
            if end_of_stream {
                put_slot_bool(c, stream, Slot::EndAfterHeaders, true)?;
            }
            emit_next_tick(c, session, "stream", &[stream, object, flags_value, raw])?;
            stream
        }
    };
    if end_of_stream {
        let null = c.null();
        call_method(c, stream, "push", &[null])?;
    }
    Ok(())
}

/// The event a header block emits on a live stream: informational headers, a response, pushed
/// headers or trailers.
fn emit_response(
    c: &mut Context<'_>,
    stream: RootId,
    category: Category,
    end_of_stream: bool,
    object: RootId,
    flags_value: RootId,
    raw: RootId,
) -> Result<(), RootedError> {
    let status = get(c, object, headers::STATUS)?;
    let status = c.rooted_value(status).and_then(|value| value.as_number());
    let event = match category {
        Category::Response
            if !end_of_stream && status.is_some_and(|status| INFORMATIONAL.contains(&status)) =>
        {
            "headers"
        }
        Category::Response => "response",
        Category::PushResponse => "push",
        _ if status.is_some_and(|status| status >= INFORMATIONAL.end) => "response",
        _ if end_of_stream => "trailers",
        Category::Request
        | Category::Headers => "headers",
    };
    emit_next_tick(c, stream, event, &[object, flags_value, raw])
}

/// A stream a header block opens: a server request with its method, or a client response.
fn open_stream(
    c: &mut Context<'_>,
    session: RootId,
    id: u32,
    object: RootId,
    end_of_stream: bool,
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let id_value = c.number(f64::from(id));
    let empty = c.object_rooted()?;
    let null = c.null();
    match session_type(c, session)? {
        SessionType::Server => {
            let class = class(c, Class::ServerHttp2Stream)?;
            let stream =
                c.construct_rooted(class, class, &[session, undefined, id_value, empty, object])?;
            if end_of_stream {
                call_method(c, stream, "push", &[null])?;
            }
            let method = get(c, object, headers::METHOD)?;
            if c.string_text(method)?.as_deref() == Some(headers::METHOD_HEAD) {
                call_method(c, stream, "end", &[])?;
                set_flag(c, stream, stream_flags::HEAD_REQUEST, true)?;
            }
            Ok(stream)
        }
        SessionType::Client => {
            let class = class(c, Class::ClientHttp2Stream)?;
            let stream =
                c.construct_rooted(class, class, &[session, undefined, id_value, empty])?;
            if end_of_stream {
                call_method(c, stream, "push", &[null])?;
            }
            call_method(c, stream, "end", &[])?;
            Ok(stream)
        }
    }
}

/// The session-level events, which reach the session itself.
fn session_event(
    c: &mut Context<'_>,
    session: RootId,
    event: SessionEvent,
) -> Result<(), RootedError> {
    match event {
        SessionEvent::RemoteSettings => on_remote_settings(c, session),
        SessionEvent::SettingsAck { duration } => {
            let callback =
                take_callback(c, session, |handle| handle.settings_callbacks.pop_front())?;
            settings_answered(c, session, callback, Some(duration))
        }
        SessionEvent::Ping { payload } => on_ping(c, session, payload),
        SessionEvent::PingAck { payload, duration } => on_ping_ack(c, session, payload, duration),
        SessionEvent::Goaway {
            code,
            last_stream,
            data,
        } => on_goaway(c, session, code, last_stream, data),
        SessionEvent::AltSvc {
            stream,
            origin,
            value,
        } => on_altsvc(c, session, stream, origin, value),
        SessionEvent::Origin { origins } => on_origin(c, session, origins),
        SessionEvent::ConnectionError { code } => on_connection_error(c, session, code),
    }
}

fn on_remote_settings(c: &mut Context<'_>, session: RootId) -> Result<(), RootedError> {
    update_timer(c, session)?;
    let undefined = c.undefined();
    put_slot(c, session, Slot::RemoteSettings, undefined)?;
    let settings = get(c, session, "remoteSettings")?;
    emit(c, session, "remoteSettings", &[settings]).map(drop)
}

fn on_ping(
    c: &mut Context<'_>,
    session: RootId,
    payload: [u8; frame::PING_LENGTH],
) -> Result<(), RootedError> {
    update_timer(c, session)?;
    let payload = buffer(c, payload.to_vec())?;
    emit(c, session, "ping", &[payload]).map(drop)
}

fn on_ping_ack(
    c: &mut Context<'_>,
    session: RootId,
    payload: [u8; frame::PING_LENGTH],
    duration: f64,
) -> Result<(), RootedError> {
    let callback = take_callback(c, session, |handle| handle.ping_callbacks.pop_front())?;
    let Some(callback) = callback else {
        return Ok(());
    };
    let null = c.null();
    let duration = c.number(duration);
    let payload = buffer(c, payload.to_vec())?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[null, duration, payload])
        .map(drop)
}

/// `onGoawayData(code, lastStreamID, buf)`.
fn on_goaway(
    c: &mut Context<'_>,
    session: RootId,
    code: u32,
    last_stream: u32,
    data: Vec<u8>,
) -> Result<(), RootedError> {
    put_slot_number(c, session, Slot::GoawayCode, f64::from(code))?;
    put_slot_number(c, session, Slot::GoawayLastStreamId, f64::from(last_stream))?;
    let code_value = c.number(f64::from(code));
    let last = c.number(f64::from(last_stream));
    let data = buffer(c, data)?;
    emit(c, session, "goaway", &[code_value, last, data])?;
    if code == ErrorCode::NoError as u32 {
        call_method(c, session, "close", &[]).map(drop)
    } else {
        let error = Fault::SessionError.error(c, &[&code.to_string()])?;
        let no_error = c.number(f64::from(ErrorCode::NoError as u32));
        call_method(c, session, "destroy", &[error, no_error]).map(drop)
    }
}

fn on_altsvc(
    c: &mut Context<'_>,
    session: RootId,
    stream: u32,
    origin: Vec<u8>,
    value: Vec<u8>,
) -> Result<(), RootedError> {
    let value = latin1_string(c, &value);
    let origin = latin1_string(c, &origin);
    let stream = c.number(f64::from(stream));
    emit(c, session, "altsvc", &[value, origin, stream]).map(drop)
}

fn on_origin(
    c: &mut Context<'_>,
    session: RootId,
    origins: Vec<Vec<u8>>,
) -> Result<(), RootedError> {
    let origins: Vec<RootId> = origins
        .iter()
        .map(|origin| latin1_string(c, origin))
        .collect();
    let origins = c.array_rooted(&origins)?;
    emit(c, session, "origin", &[origins]).map(drop)
}

/// The peer violated the protocol: the session is destroyed with the matching nghttp2 error.
fn on_connection_error(c: &mut Context<'_>, session: RootId, code: u32) -> Result<(), RootedError> {
    let reason = if code == ErrorCode::ProtocolError as u32 && connecting_preface(c, session)? {
        NghttpCode::BadClientMagic
    } else {
        NghttpCode::Protocol
    };
    let error = reason.error(c)?;
    call_method(c, session, "destroy", &[error]).map(drop)
}

/// Whether a server session failed before the client preface completed.
fn connecting_preface(c: &mut Context<'_>, session: RootId) -> Result<bool, RootedError> {
    Ok(session_type(c, session)? == SessionType::Server
        && with_connection(c, session, |connection| {
            connection.session_state().last_proc_stream_id == 0.0
        })?
        .unwrap_or(false))
}

/// The retained callback `take` removes from the session's handle, released to a local root.
fn take_callback(
    c: &mut Context<'_>,
    session: RootId,
    take: impl FnOnce(&mut SessionHandle) -> Option<RootId>,
) -> Result<Option<RootId>, RootedError> {
    let Some(key) = handle_of(c, session)? else {
        return Ok(None);
    };
    let retained = with_state(c, |state| state.sessions.get_mut(&key).and_then(take));
    Ok(retained.map(|retained| release_to_local(c, retained)))
}

/// A local root for a retained one, releasing the retained root.
pub(in super::super) fn release_to_local(c: &mut Context<'_>, retained: RootId) -> RootId {
    let local = c.scope_root(retained).unwrap_or(retained);
    c.release_root(retained);
    local
}

/// `settingsCallback(cb, ack, duration)`.
pub(super) fn settings_answered(
    c: &mut Context<'_>,
    session: RootId,
    callback: Option<RootId>,
    duration: Option<f64>,
) -> Result<(), RootedError> {
    let pending = slot_number(c, session, Slot::PendingAck)?;
    put_slot_number(c, session, Slot::PendingAck, pending - 1.0)?;
    let undefined = c.undefined();
    put_slot(c, session, Slot::LocalSettings, undefined)?;
    let callback = callback.filter(|callback| c.is_callable_rooted(*callback).unwrap_or(false));
    match duration {
        Some(duration) => {
            let settings = get(c, session, "localSettings")?;
            if let Some(callback) = callback {
                let null = c.null();
                let duration = c.number(duration);
                c.call_rooted(callback, undefined, &[null, settings, duration])?;
            }
            emit(c, session, "localSettings", &[settings]).map(drop)
        }
        None => {
            if let Some(callback) = callback {
                let error = Fault::SettingsCancel.error(c, &[])?;
                c.call_rooted(callback, undefined, &[error])?;
            }
            Ok(())
        }
    }
}
