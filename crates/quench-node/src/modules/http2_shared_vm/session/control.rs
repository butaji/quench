//! The session's commands: `ping`, `settings`, `goaway`, `altsvc`, `origin`, and the stream id and
//! window setters, with the submissions each makes to the connection.

use super::delivery::drive_object;
use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// `session.ping([payload, ]callback)`.
pub(super) fn ping(
    c: &mut Context<'_>,
    session: RootId,
    payload: RootId,
    callback: RootId,
) -> Outcome {
    ensure_live(c, session)?;
    let (payload, callback) = if c.is_callable_rooted(payload)? {
        (c.undefined(), payload)
    } else {
        (payload, callback)
    };
    let bytes = ping_payload(c, payload)?;
    validate_function(c, callback, "callback")?;
    if connecting(c, session)? || closed(c, session)? {
        let cancelled = closure(c, Member::PingCancelled, &[callback])?;
        next_tick(c, cancelled, &[])?;
        return Ok(c.undefined());
    }
    let sent = with_connection(c, session, |connection| connection.ping(bytes))?;
    let accepted = matches!(sent, Some(Ok(())));
    if accepted {
        await_ping_ack(c, session, callback)?;
    }
    Ok(c.boolean(accepted))
}

/// The eight payload bytes a ping carries: the given ones, or zeros when none are given.
fn ping_payload(
    c: &mut Context<'_>,
    payload: RootId,
) -> Result<[u8; frame::PING_LENGTH], RootedError> {
    let mut bytes = [0u8; frame::PING_LENGTH];
    if c.truthy_rooted(payload)? {
        let Some(given) = c.view_bytes_rooted(payload) else {
            return Err(
                crate::modules::util_shared_vm::argument_type_error_with_expected(
                    c,
                    payload,
                    "payload",
                    &types_expectation("Buffer,TypedArray,DataView"),
                )?,
            );
        };
        bytes = given
            .try_into()
            .map_err(|_| throw(c, Fault::PingLength, &[]))?;
    }
    Ok(bytes)
}

/// Retain a sent ping's callback until its acknowledgement, and deliver what the ping queued.
fn await_ping_ack(
    c: &mut Context<'_>,
    session: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let retained = c.retain(callback)?;
    let key = handle_of(c, session)?;
    with_state(c, |state| {
        if let Some(handle) = key.and_then(|key| state.sessions.get_mut(key)) {
            handle.ping_callbacks.push_back(retained);
        }
    });
    drive_object(c, session)
}

/// A ping callback the session cannot carry answers `ERR_HTTP2_PING_CANCEL`.
pub(super) fn ping_cancelled(c: &mut Context<'_>, callback: RootId) -> Result<(), RootedError> {
    let error = Fault::PingCancel.error(c, &[])?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error]).map(drop)
}

/// `session.settings(settings, callback)`.
pub(super) fn settings(
    c: &mut Context<'_>,
    session: RootId,
    settings: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    ensure_live(c, session)?;
    assert_is_object(c, settings, "settings", "Object")?;
    super::super::settings::validate(c, settings)?;
    if c.truthy_rooted(callback)? {
        validate_function(c, callback, "callback")?;
    }
    let pending = slot_number(c, session, Slot::PendingAck)?;
    put_slot_number(c, session, Slot::PendingAck, pending + 1.0)?;
    let copy = spread(c, settings)?;
    let submit = closure(c, Member::SubmitSettings, &[session, copy, callback])?;
    if connecting(c, session)? {
        once(c, session, "connect", submit)
    } else {
        let undefined = c.undefined();
        c.call_rooted(submit, undefined, &[]).map(drop)
    }
}

/// `submitSettings(settings, callback)`.
pub(super) fn submit_settings(
    c: &mut Context<'_>,
    session: RootId,
    settings: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, session)? {
        return Ok(());
    }
    update_timer(c, session)?;
    let entries = super::super::settings::entries(c, settings)?;
    let submitted = with_connection(c, session, |connection| connection.submit_settings(entries))?;
    if matches!(submitted, Some(Err(Refusal::TooManyPending))) {
        let error = Fault::MaxPendingSettingsAck.error(c, &[])?;
        return call_method(c, session, "destroy", &[error]).map(drop);
    }
    let retained = c.retain(callback)?;
    let key = handle_of(c, session)?;
    with_state(c, |state| {
        if let Some(handle) = key.and_then(|key| state.sessions.get_mut(key)) {
            handle.settings_callbacks.push_back(retained);
        }
    });
    drive_object(c, session)
}

/// `session.goaway(code, lastStreamID, opaqueData)`.
pub(super) fn goaway(
    c: &mut Context<'_>,
    session: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    ensure_live(c, session)?;
    let undefined = c.undefined();
    let given: Vec<Option<RootId>> = (0..GOAWAY_ARGUMENTS)
        .map(|index| {
            args.get(index)
                .copied()
                .filter(|value| !is_undefined(c, *value))
        })
        .collect();
    let code = match given[0] {
        Some(code) => code,
        None => c.number(f64::from(ErrorCode::NoError as u32)),
    };
    let last = match given[1] {
        Some(last) => last,
        None => c.number(0.0),
    };
    let data = given[GOAWAY_DATA].unwrap_or(undefined);
    check_goaway_data(c, data)?;
    validate_number(c, code, "code")?;
    validate_number(c, last, "lastStreamID")?;
    let submit = closure(c, Member::SubmitGoaway, &[session, code, last, data])?;
    if connecting(c, session)? {
        once(c, session, "connect", submit)
    } else {
        c.call_rooted(submit, undefined, &[]).map(drop)
    }
}

/// `opaqueData`, when given, is a buffer view.
fn check_goaway_data(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    ensure_built(
        !(!is_undefined(c, data) && c.view_bytes_rooted(data).is_none()),
        || {
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                data,
                "opaqueData",
                &types_expectation("Buffer,TypedArray,DataView"),
            )
        },
    )?;
    Ok(())
}

/// `submitGoaway(code, last, data)`.
pub(super) fn submit_goaway(
    c: &mut Context<'_>,
    session: RootId,
    code: RootId,
    last: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, session)? {
        return Ok(());
    }
    update_timer(c, session)?;
    let code = c.to_number(code)? as u32;
    let last = c.to_number(last)?.max(0.0) as u32;
    let data = c.view_bytes_rooted(data).unwrap_or_default();
    with_connection(c, session, |connection| {
        connection.goaway(code, last, &data)
    })?;
    drive_object(c, session)
}

/// `serverSession.altsvc(alt, originOrStream)`.
pub(super) fn altsvc(
    c: &mut Context<'_>,
    session: RootId,
    alt: RootId,
    origin_or_stream: RootId,
) -> Result<(), RootedError> {
    ensure_live(c, session)?;
    let (stream, origin) = altsvc_target(c, origin_or_stream)?;
    check_altsvc_alt(c, alt, origin.len())?;
    let value = latin1(c, alt)?;
    with_connection(c, session, |connection| {
        connection.altsvc(stream, origin.as_bytes(), &value)
    })?;
    drive_object(c, session)
}

/// The stream an `altsvc` call names (0 for an origin) and the origin it names (empty for a
/// stream).
fn altsvc_target(
    c: &mut Context<'_>,
    origin_or_stream: RootId,
) -> Result<(u32, String), RootedError> {
    if let Some(text) = c.string_text(origin_or_stream)? {
        return Ok((0, altsvc_url_origin(c, text)?));
    }
    if let Some(number) = c
        .rooted_value(origin_or_stream)
        .and_then(|value| value.as_number())
    {
        return Ok((
            altsvc_stream_id(c, origin_or_stream, number)?,
            String::new(),
        ));
    }
    if is_undefined(c, origin_or_stream) {
        return Ok((0, String::new()));
    }
    Ok((0, altsvc_object_origin(c, origin_or_stream)?))
}

/// The origin a URL text names, which must be a real origin.
fn altsvc_url_origin(c: &mut Context<'_>, text: String) -> Result<String, RootedError> {
    let text = c.string_rooted(&text);
    let url = attempt(url(c, text))?;
    let origin = match url {
        Ok(url) => {
            let value = get(c, url, "origin")?;
            c.to_string(value)?
        }
        Err(_) => "null".to_owned(),
    };
    if origin == "null" {
        return Err(throw(c, Fault::AltsvcInvalidOrigin, &[]));
    }
    Ok(origin)
}

/// The stream id a number names: a positive integer below 2^32.
fn altsvc_stream_id(
    c: &mut Context<'_>,
    origin_or_stream: RootId,
    number: f64,
) -> Result<u32, RootedError> {
    if number.fract() != 0.0 || number <= 0.0 || number > MAX_STREAMS {
        return Err(out_of_range(
            c,
            "originOrStream",
            "> 0 && < 4294967296",
            origin_or_stream,
            Decoration::Shown,
        ));
    }
    Ok(number as u32)
}

/// The origin of an object's `origin` property, which must be a non-empty string.
fn altsvc_object_origin(
    c: &mut Context<'_>,
    origin_or_stream: RootId,
) -> Result<String, RootedError> {
    let value = if c.is_object_rooted(origin_or_stream)? {
        get(c, origin_or_stream, "origin")?
    } else {
        c.undefined()
    };
    let Some(text) = c.string_text(value)? else {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                origin_or_stream,
                "originOrStream",
                &types_expectation("string,number,URL,Object"),
            )?,
        );
    };
    if text == "null" || text.is_empty() {
        return Err(throw(c, Fault::AltsvcInvalidOrigin, &[]));
    }
    Ok(text)
}

/// The `alt` value of an `altsvc` call: a quoted-printable string whose length fits the frame
/// together with the origin.
fn check_altsvc_alt(
    c: &mut Context<'_>,
    alt: RootId,
    origin_length: usize,
) -> Result<(), RootedError> {
    let Some(value) = c.string_text(alt)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, alt, "alt", "string",
        )?);
    };
    let quoted = value
        .chars()
        .all(|ch| matches!(ch, '\t' | ' '..='[' | ']'..='~' | '\u{80}'..='\u{ff}'));
    if !quoted {
        let message = "The argument 'alt' is invalid";
        return Err(crate::modules::node_errors_shared_vm::throw_coded(
            c,
            crate::modules::node_errors_shared_vm::ErrorClass::TypeError,
            crate::modules::codes::INVALID_CHAR,
            message,
        ));
    }
    if value.len() + origin_length > MAX_ALTSVC {
        return Err(throw(c, Fault::AltsvcLength, &[]));
    }
    Ok(())
}

/// `serverSession.origin(...origins)`.
pub(super) fn origin(
    c: &mut Context<'_>,
    session: RootId,
    origins: &[RootId],
) -> Result<(), RootedError> {
    ensure_live(c, session)?;
    if origins.is_empty() {
        return Ok(());
    }
    let mut serialized = Vec::new();
    let mut length = 0;
    for &origin in origins {
        let text = origin_text(c, origin)?;
        length += text.len();
        serialized.push(text.into_bytes());
    }
    if length > MAX_ALTSVC {
        return Err(throw(c, Fault::OriginLength, &[]));
    }
    with_connection(c, session, |connection| connection.origin(&serialized))?;
    drive_object(c, session)
}

/// One origin argument's text: a URL's origin, an object's `origin`, or the string itself.
fn origin_text(c: &mut Context<'_>, origin: RootId) -> Result<String, RootedError> {
    let value = if c.string_text(origin)?.is_some() {
        let url = attempt(url(c, origin))?;
        match url {
            Ok(url) => get(c, url, "origin")?,
            Err(_) => c.string_rooted("null"),
        }
    } else if c.is_object_rooted(origin)? {
        get(c, origin, "origin")?
    } else {
        origin
    };
    let Some(text) = c.string_text(value)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, value, "origin", "string",
        )?);
    };
    if text == "null" {
        return Err(throw(c, Fault::InvalidOrigin, &[]));
    }
    Ok(text)
}

/// `session.setNextStreamID(id)`.
pub(super) fn set_next_stream_id(
    c: &mut Context<'_>,
    session: RootId,
    args: Arguments<'_>,
) -> Outcome {
    ensure_live(c, session)?;
    let id = validate_number(c, args.at(0), "id")?;
    if id <= 0.0 || id > MAX_STREAMS {
        let range = format!("> 0 and <= {}", number_text(MAX_STREAMS));
        return Err(out_of_range(c, "id", &range, args.at(0), Decoration::Shown));
    }
    with_connection(c, session, |connection| {
        connection.set_next_stream_id(id as u32)
    })?;
    Ok(args.undefined)
}

/// `session.setLocalWindowSize(windowSize)`.
pub(super) fn set_local_window_size(
    c: &mut Context<'_>,
    session: RootId,
    args: Arguments<'_>,
) -> Outcome {
    ensure_live(c, session)?;
    let size = validate_integer(c, args.at(0), "windowSize", 0.0, f64::from(i32::MAX))?;
    with_connection(c, session, |connection| {
        connection.set_local_window_size(size as i64)
    })?;
    drive_object(c, session)?;
    Ok(args.undefined)
}
