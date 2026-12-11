//! Responses: `respond` and `additionalHeaders`, and the head each submits.

use super::state::{closed, destroyed, drive, stream_strict, update_timer, with_connection};
use super::*;

/// `stream.respond(headers, options)`.
pub(super) fn respond(
    c: &mut Context<'_>,
    stream: RootId,
    given: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, stream)? || closed(c, stream)? {
        return Err(throw(c, Fault::InvalidStream, &[]));
    }
    if has_flag(c, stream, stream_flags::HEADERS_SENT)? {
        return Err(throw(c, Fault::HeadersSent, &[]));
    }
    assert_is_object(c, options, "options", "Object")?;
    let options = spread(c, options)?;
    update_timer(c, stream)?;
    let mut end_stream = truthy_member(c, options, "endStream")?;
    let want_trailers = truthy_member(c, options, "waitForTrailers")?;
    if want_trailers {
        set_flag(c, stream, stream_flags::HAS_TRAILERS, true)?;
    }
    let strict = stream_strict(c, stream)?;
    let head = headers::response(c, given, options, strict)?;
    let slot = if c.is_array_rooted(head.headers)? {
        Slot::RawHeaders
    } else {
        Slot::SentHeaders
    };
    put_slot(c, stream, slot, head.headers)?;
    set_flag(c, stream, stream_flags::HEADERS_SENT, true)?;
    if end_stream
        || NO_PAYLOAD_STATUSES.contains(&head.status)
        || has_flag(c, stream, stream_flags::HEAD_REQUEST)?
    {
        end_stream = true;
        call_method(c, stream, "end", &[])?;
    }
    submit_head(c, stream, &head.fields, end_stream, want_trailers)?;
    drive(c, stream)
}

/// Submit a head's HEADERS frame, asking for its trailers when they follow the frame.
pub(super) fn submit_head(
    c: &mut Context<'_>,
    stream: RootId,
    fields: &[Field],
    end_stream: bool,
    want_trailers: bool,
) -> Result<(), RootedError> {
    with_connection(c, stream, |connection, id| {
        let submitted = connection.submit_headers(id, fields, end_stream);
        if want_trailers && !end_stream {
            connection.want_trailers(id);
        }
        submitted
    })?;
    Ok(())
}

/// `stream.additionalHeaders(headers)`.
pub(super) fn additional_headers(
    c: &mut Context<'_>,
    stream: RootId,
    given: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, stream)? || closed(c, stream)? {
        return Err(throw(c, Fault::InvalidStream, &[]));
    }
    if has_flag(c, stream, stream_flags::HEADERS_SENT)? {
        return Err(throw(c, Fault::HeadersAfterRespond, &[]));
    }
    assert_is_object(c, given, "headers", "Object")?;
    let headers = headers::null_copy(c, given)?;
    informational_status(c, headers)?;
    update_timer(c, stream)?;
    let strict = stream_strict(c, stream)?;
    let fields = headers::fields(c, headers, Pseudo::Response, strict)?;
    let info = get_slot(c, stream, Slot::InfoHeaders)?;
    if c.truthy_rooted(info)? {
        call_method(c, info, "push", &[headers])?;
    } else {
        let info = c.array_rooted(&[headers])?;
        put_slot(c, stream, Slot::InfoHeaders, info)?;
    }
    submit_head(c, stream, &fields, false, false)?;
    drive(c, stream)
}

/// The `:status` of an informational header block: a `1xx` other than 101.
fn informational_status(c: &mut Context<'_>, headers: RootId) -> Result<(), RootedError> {
    let status = get(c, headers, headers::STATUS)?;
    if is_nullish(c, status) {
        return Ok(());
    }
    let code = f64::from(c.to_number(status)? as i32);
    let code_value = c.number(code);
    put(c, headers, headers::STATUS, code_value)?;
    if code == STATUS_SWITCHING_PROTOCOLS {
        return Err(throw(c, Fault::Status101, &[]));
    }
    if !INFORMATIONAL.contains(&code) {
        let shown = c.to_string(code_value)?;
        return Err(throw(c, Fault::InvalidInfoStatus, &[&shown]));
    }
    Ok(())
}
