//! The session's readable properties: its origin set, its goaway fields, its state and settings,
//! and its inspection.

use super::*;

/// `session.originSet`: the session's own origin, once it is encrypted and live.
pub(super) fn origin_set(c: &mut Context<'_>, session: RootId) -> Outcome {
    let encrypted = slot_truthy(c, session, Slot::Encrypted)?;
    if !encrypted || destroyed(c, session)? {
        return Ok(c.undefined());
    }
    let socket = get_slot(c, session, Slot::Socket)?;
    let mut origins = Vec::new();
    let servername = get(c, socket, "servername")?;
    if c.is_object_rooted(socket)? && !is_nullish(c, servername) {
        let mut text = format!("https://{}", c.to_string(servername)?);
        let port = get(c, socket, "remotePort")?;
        if !is_nullish(c, port) {
            text.push(':');
            text.push_str(&c.to_string(port)?);
        }
        let text = c.string_rooted(&text);
        let url = url(c, text)?;
        origins.push(get(c, url, "origin")?);
    }
    c.array_rooted(&origins)
}

/// The goaway code or last stream id the session received, or the default when none arrived.
pub(super) fn goaway_field(
    c: &mut Context<'_>,
    session: RootId,
    slot: Slot,
    default: f64,
) -> Outcome {
    let value = get_slot(c, session, slot)?;
    if c.truthy_rooted(value)? {
        Ok(value)
    } else {
        Ok(c.number(default))
    }
}

/// `session.state`: the connection's window, stream and table counters.
pub(super) fn session_state(c: &mut Context<'_>, session: RootId) -> Outcome {
    let object = c.object_rooted()?;
    if connecting(c, session)? || destroyed(c, session)? {
        return Ok(object);
    }
    let Some(state) = with_connection(c, session, |connection| connection.session_state())? else {
        return Ok(object);
    };
    let fields = [
        (
            "effectiveLocalWindowSize",
            state.effective_local_window_size,
        ),
        ("effectiveRecvDataLength", state.effective_recv_data_length),
        ("nextStreamID", state.next_stream_id),
        ("localWindowSize", state.local_window_size),
        ("lastProcStreamID", state.last_proc_stream_id),
        ("remoteWindowSize", state.remote_window_size),
        ("outboundQueueSize", state.outbound_queue_size),
        ("deflateDynamicTableSize", state.deflate_dynamic_table_size),
        ("inflateDynamicTableSize", state.inflate_dynamic_table_size),
    ];
    for (name, value) in fields {
        crate::modules::stream_shared_vm::put_number(c, object, name, value)?;
    }
    Ok(object)
}

/// The `localSettings` or `remoteSettings` getter: cached until the settings change.
pub(super) fn settings_of(c: &mut Context<'_>, session: RootId, cache: Slot) -> Outcome {
    let cached = get_slot(c, session, cache)?;
    if !is_undefined(c, cached) {
        return Ok(cached);
    }
    if destroyed(c, session)? || connecting(c, session)? {
        return c.object_rooted();
    }
    let remote = matches!(cache, Slot::RemoteSettings);
    let Some(settings) = with_connection(c, session, |connection| {
        if remote {
            connection.remote
        } else {
            connection.local
        }
    })?
    else {
        return c.object_rooted();
    };
    let object = super::super::settings::object(c, &settings)?;
    put_slot(c, session, cache, object)?;
    Ok(object)
}

/// `session.inspect()`: the session's type and its readable properties.
pub(super) fn inspect(c: &mut Context<'_>, this: RootId, args: Arguments<'_>) -> Outcome {
    let fields = c.object_rooted()?;
    let session_type = get_slot(c, this, Slot::Type)?;
    put(c, fields, "type", session_type)?;
    for name in [
        "closed",
        "destroyed",
        "state",
        "localSettings",
        "remoteSettings",
    ] {
        let value = get(c, this, name)?;
        put(c, fields, name, value)?;
    }
    inspect_as(c, this, args.at(0), "Http2Session", fields)
}
