//! Server push: `pushStream`, the push promise it submits, and the pushed stream it opens.

use super::state::{
    closed, destroyed, drive, session_of, stream_strict, update_timer, with_connection,
};
use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// `stream.pushStream(headers, options, callback)`.
pub(super) fn push_stream(
    c: &mut Context<'_>,
    stream: RootId,
    given: RootId,
    options: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    ensure(!push_allowed(c, stream)?, || {
        throw(c, Fault::PushDisabled, &[])
    })?;
    let id = slot_number(c, stream, Slot::Id)?;
    if server_initiated(id as u32) {
        return Err(throw(c, Fault::NestedPush, &[]));
    }
    let Some(session) = session_of(c, stream)? else {
        return Ok(());
    };
    update_timer(c, stream)?;
    let (options, callback, end_stream) = push_options(c, options, callback)?;
    assert_is_object(c, given, "headers", "Object")?;
    let headers = headers::null_copy(c, given)?;
    let head_request = push_request_head(c, stream, headers, options)?;
    let end_stream = end_stream || head_request;
    let strict = stream_strict(c, stream)?;
    let fields = headers::fields(c, headers, Pseudo::Request, strict)?;
    let Some(promised) = submit_push_promise(c, stream, callback, &fields)? else {
        return Ok(());
    };
    let framing = (end_stream, head_request);
    let pushed = start_pushed(c, session, promised, options, headers, framing)?;
    let null = c.null();
    let zero = c.number(0.0);
    next_tick(c, callback, &[null, pushed, headers, zero])?;
    drive(c, stream)
}

/// Whether the stream's session has the peer's push enabled.
pub(super) fn push_allowed(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    if destroyed(c, stream)? || closed(c, stream)? {
        return Ok(false);
    }
    let Some(session) = session_of(c, stream)? else {
        return Ok(false);
    };
    if session::closed(c, session)? || session::destroyed(c, session)? {
        return Ok(false);
    }
    let settings = get(c, session, "remoteSettings")?;
    truthy_member(c, settings, "enablePush")
}

/// The pushed request's `options` and `callback`, and its `endStream`. A callable in the
/// options place is the callback.
fn push_options(
    c: &mut Context<'_>,
    options: RootId,
    callback: RootId,
) -> Result<(RootId, RootId, bool), RootedError> {
    let (options, callback) = if c.is_callable_rooted(options)? {
        (c.undefined(), options)
    } else {
        (options, callback)
    };
    validate_function(c, callback, "callback")?;
    assert_is_object(c, options, "options", "Object")?;
    let options = spread(c, options)?;
    let end_stream = truthy_member(c, options, "endStream")?;
    put_bool(c, options, "endStream", end_stream)?;
    Ok((options, callback, end_stream))
}

/// Prepare a pushed request's head: fill its defaults, and report whether it is a HEAD
/// request, which carries no body (`endStream` is set on the options).
fn push_request_head(
    c: &mut Context<'_>,
    stream: RootId,
    headers: RootId,
    options: RootId,
) -> Result<bool, RootedError> {
    fill_request_defaults(c, stream, headers)?;
    let method = get(c, headers, headers::METHOD)?;
    let head_request = c.string_text(method)?.as_deref() == Some(headers::METHOD_HEAD);
    if head_request {
        put_bool(c, options, "endStream", true)?;
    }
    Ok(head_request)
}

/// Fill the `:method`, `:authority`, `:scheme` and `:path` a pushed request lacks, from the
/// stream's own values where it has them.
fn fill_request_defaults(
    c: &mut Context<'_>,
    stream: RootId,
    headers: RootId,
) -> Result<(), RootedError> {
    let defaults = [
        (headers::METHOD, None),
        (headers::AUTHORITY, Some(Slot::Authority)),
        (headers::SCHEME, Some(Slot::Protocol)),
        (headers::PATH, None),
    ];
    for (name, slot) in defaults {
        let value = if name == headers::AUTHORITY {
            headers::authority(c, headers)?
        } else {
            get(c, headers, name)?
        };
        if !is_undefined(c, value) {
            continue;
        }
        let default = match (name, slot) {
            (_, Some(slot)) => get_slot(c, stream, slot)?,
            (headers::METHOD, None) => c.string_rooted(headers::METHOD_GET),
            _ => c.string_rooted("/"),
        };
        put(c, headers, name, default)?;
    }
    Ok(())
}

/// Submit the push promise for `fields`: its promised stream id, or `None` when it is refused
/// (its callback hears why) or the connection is gone.
fn submit_push_promise(
    c: &mut Context<'_>,
    stream: RootId,
    callback: RootId,
    fields: &[Field],
) -> Result<Option<u32>, RootedError> {
    match with_connection(c, stream, |connection, id| {
        connection.submit_push_promise(id, fields)
    })? {
        Some(Ok(promised)) => Ok(Some(promised)),
        Some(Err(refusal)) => refuse_push(c, callback, refusal).map(|()| None),
        None => Ok(None),
    }
}

/// A refused push promise: its callback gets the refusal's error on the next tick.
fn refuse_push(c: &mut Context<'_>, callback: RootId, refusal: Refusal) -> Result<(), RootedError> {
    let fault = match refusal {
        Refusal::OutOfStreams => Fault::OutOfStreams,
        Refusal::StreamClosed | Refusal::TooManyPending => Fault::InvalidStream,
    };
    let error = fault.error(c, &[])?;
    next_tick(c, callback, &[error])
}

/// The `ServerHttp2Stream` a granted push promise opens, with its head received. `framing` is
/// `(endStream, headRequest)`: the stream is ended when the request has no body, and flagged
/// as a HEAD request when it is one.
fn start_pushed(
    c: &mut Context<'_>,
    session: RootId,
    promised: u32,
    options: RootId,
    headers: RootId,
    framing: (bool, bool),
) -> Result<RootId, RootedError> {
    let (end_stream, head_request) = framing;
    let class = class(c, Class::ServerHttp2Stream)?;
    let undefined = c.undefined();
    let id_value = c.number(f64::from(promised));
    let pushed = c.construct_rooted(
        class,
        class,
        &[session, undefined, id_value, options, headers],
    )?;
    put_slot(c, pushed, Slot::SentHeaders, headers)?;
    let null = c.null();
    call_method(c, pushed, "push", &[null])?;
    if end_stream {
        call_method(c, pushed, "end", &[])?;
    }
    if head_request {
        set_flag(c, pushed, stream_flags::HEAD_REQUEST, true)?;
    }
    Ok(pushed)
}
