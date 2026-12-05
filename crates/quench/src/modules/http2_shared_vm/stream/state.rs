//! A stream's host-side state: its flags, slots, session, handle and protocol state, and
//! the queries and reads over them.

use super::*;

/// The stream's flag `flag` as a boolean member value.
pub(super) fn flag_value(c: &mut Context<'_>, stream: RootId, flag: u32) -> Outcome {
    let on = has_flag(c, stream, flag)?;
    Ok(c.boolean(on))
}

pub(in super::super) fn destroyed(
    c: &mut Context<'_>,
    stream: RootId,
) -> Result<bool, RootedError> {
    truthy_member(c, stream, "destroyed")
}

pub(super) fn closed(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    has_flag(c, stream, stream_flags::CLOSED)
}

pub(super) fn pending(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    let id = get_slot(c, stream, Slot::Id)?;
    Ok(is_undefined(c, id))
}

pub(super) fn session_of(
    c: &mut Context<'_>,
    stream: RootId,
) -> Result<Option<RootId>, RootedError> {
    let session = get_slot(c, stream, Slot::Session)?;
    Ok(c.is_object_rooted(session)?.then_some(session))
}

pub(super) fn is_server(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    match session_of(c, stream)? {
        Some(session) => Ok(session::session_type(c, session)? == SessionType::Server),
        None => Ok(false),
    }
}

/// Whether the stream's session enforces single-value fields (`strictSingleValueFields`).
pub(super) fn stream_strict(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    let session = get_slot(c, stream, Slot::Session)?;
    strict_single_values(c, session)
}

/// The stream's protocol id and its session's handle, while both are live.
pub(super) fn live(c: &mut Context<'_>, stream: RootId) -> Result<Option<(u64, u32)>, RootedError> {
    let Some(key) = handle_of(c, stream)? else {
        return Ok(None);
    };
    Ok(with_state(c, |state| {
        let stream = state.streams.get(&key)?;
        Some((stream.session, stream.id?))
    }))
}

/// Run `f` over the connection carrying the stream, with the stream's id.
pub(super) fn with_connection<T>(
    c: &mut Context<'_>,
    stream: RootId,
    f: impl FnOnce(&mut Connection, u32) -> T,
) -> Result<Option<T>, RootedError> {
    let Some((session, id)) = live(c, stream)? else {
        return Ok(None);
    };
    Ok(with_state(c, |state| {
        state
            .sessions
            .get_mut(&session)?
            .connection
            .as_mut()
            .map(|connection| f(connection, id))
    }))
}

pub(super) fn drive(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    match live(c, stream)? {
        Some((session, _)) => session::drive(c, session),
        None => Ok(()),
    }
}

/// `stream[kUpdateTimer]()`.
pub(in super::super) fn update_timer(
    c: &mut Context<'_>,
    stream: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, stream)? {
        return Ok(());
    }
    session::update_timer(c, stream)?;
    if let Some(session) = session_of(c, stream)? {
        session::update_timer(c, session)?;
    }
    Ok(())
}

/// `stream[kInit](id, handle)`.
pub(in super::super) fn init(
    c: &mut Context<'_>,
    stream: RootId,
    id: u32,
) -> Result<(), RootedError> {
    set_flag(c, stream, stream_flags::READY, true)?;
    if let Some(key) = handle_of(c, stream)? {
        with_state(c, |state| {
            let Some(handle) = state.streams.get_mut(&key) else {
                return;
            };
            handle.id = Some(id);
            let session = handle.session;
            if let Some(session) = state.sessions.get_mut(&session) {
                session.pending.retain(|pending| *pending != key);
                session.streams.insert(id, key);
            }
        });
    }
    put_slot_number(c, stream, Slot::Id, f64::from(id))?;
    call_method(c, stream, "uncork", &[])?;
    emit(c, stream, "ready", &[]).map(drop)
}

pub(in super::super) fn set_pending_request(
    c: &mut Context<'_>,
    stream: RootId,
    request: PendingRequest,
) -> Result<(), RootedError> {
    let Some(key) = handle_of(c, stream)? else {
        return Ok(());
    };
    with_state(c, |state| {
        if let Some(handle) = state.streams.get_mut(&key) {
            handle.request = Some(request);
        }
    });
    Ok(())
}

pub(in super::super) fn take_pending_request(
    c: &mut Context<'_>,
    stream: RootId,
) -> Result<Option<PendingRequest>, RootedError> {
    let Some(key) = handle_of(c, stream)? else {
        return Ok(None);
    };
    Ok(with_state(c, |state| {
        state
            .streams
            .get_mut(&key)
            .and_then(|handle| handle.request.take())
    }))
}

pub(super) fn sent_headers(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let sent = get_slot(c, stream, Slot::SentHeaders)?;
    let raw = get_slot(c, stream, Slot::RawHeaders)?;
    if c.truthy_rooted(sent)? || !c.truthy_rooted(raw)? {
        return Ok(sent);
    }
    let object = c.null_object_rooted()?;
    let values = c.array_like_values_rooted(raw)?;
    for pair in values.chunks(headers::PAIR) {
        let (key, value) = (
            pair[0],
            pair.get(1).copied().unwrap_or_else(|| c.undefined()),
        );
        let existing = c.get_property_rooted(object, key)?;
        if is_undefined(c, existing) {
            c.set_property_rooted(object, key, value, object)?;
        } else if c.is_array_rooted(existing)? {
            call_method(c, existing, "push", &[value])?;
        } else {
            let both = c.array_rooted(&[existing, value])?;
            c.set_property_rooted(object, key, both, object)?;
        }
    }
    let key = class(c, Class::SensitiveHeaders)?;
    let sensitive = c.get_property_rooted(raw, key)?;
    if !is_undefined(c, sensitive) {
        c.set_property_rooted(object, key, sensitive, object)?;
    }
    put_slot(c, stream, Slot::SentHeaders, object)?;
    Ok(object)
}

pub(super) fn stream_state(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let object = c.object_rooted()?;
    if destroyed(c, stream)? || pending(c, stream)? {
        return Ok(object);
    }
    let Some(state) = with_connection(c, stream, |connection, id| connection.stream_state(id))?
    else {
        return Ok(object);
    };
    put_number(c, object, "state", f64::from(state.phase as u8))?;
    put_number(c, object, "weight", DEFAULT_WEIGHT)?;
    put_number(c, object, "sumDependencyWeight", 0.0)?;
    put_number(
        c,
        object,
        "localClose",
        f64::from(u8::from(state.local_close)),
    )?;
    put_number(
        c,
        object,
        "remoteClose",
        f64::from(u8::from(state.remote_close)),
    )?;
    put_number(c, object, "localWindowSize", state.local_window_size)?;
    Ok(object)
}

/// `bufferSize`: the duplex's queued length plus the chunks still awaiting their framing.
pub(super) fn buffered_length(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let length = crate::modules::stream_shared_vm::number(c, stream, "writableLength")?;
    let queued = handle_of(c, stream)?
        .map(|key| {
            with_state(c, |state| {
                state
                    .streams
                    .get(&key)
                    .map_or(0, |stream| stream.writes.len())
            })
        })
        .unwrap_or(0);
    Ok(c.number(length + queued as f64))
}

/// `util.inspect` of the stream: its id, flags, states and writable and readable state.
pub(super) fn inspect(c: &mut Context<'_>, stream: RootId, target: RootId) -> Outcome {
    let fields = c.object_rooted()?;
    let id = get_slot(c, stream, Slot::Id)?;
    let id = if c.truthy_rooted(id)? {
        id
    } else {
        c.string_rooted("<pending>")
    };
    put(c, fields, "id", id)?;
    for (field, name) in [
        ("closed", "closed"),
        ("destroyed", "destroyed"),
        ("state", "state"),
        ("readableState", "_readableState"),
        ("writableState", "_writableState"),
    ] {
        let value = get(c, stream, name)?;
        put(c, fields, field, value)?;
    }
    inspect_as(c, stream, target, "Http2Stream", fields)
}
