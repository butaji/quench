//! The response's header and trailer members, and the validation every header write shares
//! (`kSetHeader`, `kAppendHeader`, `assertValidHeader`).

use super::*;
use crate::modules::http2_shared_vm::faults::Fault;
use crate::modules::http2_shared_vm::throw;
use crate::modules::js::is_nullish;
use crate::modules::util_shared_vm::validate_string;

/// The group of this domain that answers `member`, or `None` when another domain does.
pub(super) fn route(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Option<Outcome> {
    match member {
        Member::StatusMessage
        | Member::SetStatusMessage
        | Member::SetTrailer
        | Member::AddTrailers
        | Member::GetHeader
        | Member::GetHeaderNames
        | Member::GetHeaders => Some(response_header_access(c, this, args, member)),
        Member::HasHeader
        | Member::RemoveHeader
        | Member::SetHeader
        | Member::AppendHeader
        | Member::FlushHeaders => Some(response_header_changes(c, this, args, member)),
        Member::RequestConstruct
        | Member::RequestAborted
        | Member::RequestComplete
        | Member::RequestStream
        | Member::RequestHeaders
        | Member::RequestRawHeaders
        | Member::RequestTrailers
        | Member::RequestRawTrailers
        | Member::HttpVersionMajor
        | Member::HttpVersionMinor
        | Member::HttpVersion
        | Member::RequestSocket
        | Member::RequestRead
        | Member::Method
        | Member::SetMethod
        | Member::Authority
        | Member::Scheme
        | Member::Url
        | Member::SetUrl
        | Member::RequestSetTimeout
        | Member::ResponseConstruct
        | Member::Header
        | Member::WritableEnded
        | Member::ResponseSocket
        | Member::ResponseStream
        | Member::HeadersSent
        | Member::SendDate
        | Member::SetSendDate
        | Member::StatusCode
        | Member::SetStatusCode
        | Member::WritableCorked
        | Member::WritableHighWaterMark
        | Member::WritableFinished
        | Member::WritableLength
        | Member::WritableObjectMode
        | Member::WritableNeedDrain
        | Member::WriteHead
        | Member::Cork
        | Member::Uncork
        | Member::Write
        | Member::End
        | Member::Destroy
        | Member::ResponseSetTimeout
        | Member::CreatePushResponse
        | Member::WriteContinue
        | Member::WriteInformation
        | Member::WriteEarlyHints
        | Member::StreamData
        | Member::StreamTrailers
        | Member::StreamEnd
        | Member::StreamError
        | Member::StreamAbortedRequest
        | Member::StreamCloseRequest
        | Member::StreamTimeout
        | Member::RequestPause
        | Member::RequestResume
        | Member::ResumeStream
        | Member::StreamDrain
        | Member::StreamCloseResponse
        | Member::StreamTrailersReady
        | Member::PushResponse
        | Member::SocketHas
        | Member::SocketGet
        | Member::SocketSet
        | Member::SocketPrototype => None,
    }
}

/// The response members that read headers and trailers, and the status message.
pub(super) fn response_header_access(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::StatusMessage => {
            warn_status_message(c)?;
            Ok(c.string_rooted(""))
        }
        Member::SetStatusMessage => undefined_on_ok(warn_status_message(c), undefined),
        Member::SetTrailer => undefined_on_ok(set_trailer(c, this, at(0), at(1)), undefined),
        Member::AddTrailers => undefined_on_ok(add_trailers(c, this, at(0)), undefined),
        Member::GetHeader => get_header(c, this, at(0)),
        Member::GetHeaderNames => header_names(c, this),
        Member::RequestConstruct
        | Member::RequestAborted
        | Member::RequestComplete
        | Member::RequestStream
        | Member::RequestHeaders
        | Member::RequestRawHeaders
        | Member::RequestTrailers
        | Member::RequestRawTrailers
        | Member::HttpVersionMajor
        | Member::HttpVersionMinor
        | Member::HttpVersion
        | Member::RequestSocket
        | Member::RequestRead
        | Member::Method
        | Member::SetMethod
        | Member::Authority
        | Member::Scheme
        | Member::Url
        | Member::SetUrl
        | Member::RequestSetTimeout
        | Member::ResponseConstruct
        | Member::Header
        | Member::WritableEnded
        | Member::ResponseSocket
        | Member::ResponseStream
        | Member::HeadersSent
        | Member::SendDate
        | Member::SetSendDate
        | Member::StatusCode
        | Member::SetStatusCode
        | Member::WritableCorked
        | Member::WritableHighWaterMark
        | Member::WritableFinished
        | Member::WritableLength
        | Member::WritableObjectMode
        | Member::WritableNeedDrain
        | Member::GetHeaders
        | Member::HasHeader
        | Member::RemoveHeader
        | Member::SetHeader
        | Member::AppendHeader
        | Member::FlushHeaders
        | Member::WriteHead
        | Member::Cork
        | Member::Uncork
        | Member::Write
        | Member::End
        | Member::Destroy
        | Member::ResponseSetTimeout
        | Member::CreatePushResponse
        | Member::WriteContinue
        | Member::WriteInformation
        | Member::WriteEarlyHints
        | Member::StreamData
        | Member::StreamTrailers
        | Member::StreamEnd
        | Member::StreamError
        | Member::StreamAbortedRequest
        | Member::StreamCloseRequest
        | Member::StreamTimeout
        | Member::RequestPause
        | Member::RequestResume
        | Member::ResumeStream
        | Member::StreamDrain
        | Member::StreamCloseResponse
        | Member::StreamTrailersReady
        | Member::PushResponse
        | Member::SocketHas
        | Member::SocketGet
        | Member::SocketSet
        | Member::SocketPrototype => {
            let headers = get_slot(c, this, Slot::Headers)?;
            headers::null_copy(c, headers)
        }
    }
}

/// The response members that test, remove, set, append or flush headers.
pub(super) fn response_header_changes(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::HasHeader => has_header(c, this, at(0)),
        Member::RemoveHeader => undefined_on_ok(remove_header(c, this, at(0)), undefined),
        Member::SetHeader => {
            undefined_on_ok(checked_header(c, this, at(0), at(1), set_header), undefined)
        }
        Member::AppendHeader => undefined_on_ok(
            checked_header(c, this, at(0), at(1), append_header),
            undefined,
        ),
        Member::RequestConstruct
        | Member::RequestAborted
        | Member::RequestComplete
        | Member::RequestStream
        | Member::RequestHeaders
        | Member::RequestRawHeaders
        | Member::RequestTrailers
        | Member::RequestRawTrailers
        | Member::HttpVersionMajor
        | Member::HttpVersionMinor
        | Member::HttpVersion
        | Member::RequestSocket
        | Member::RequestRead
        | Member::Method
        | Member::SetMethod
        | Member::Authority
        | Member::Scheme
        | Member::Url
        | Member::SetUrl
        | Member::RequestSetTimeout
        | Member::ResponseConstruct
        | Member::Header
        | Member::WritableEnded
        | Member::ResponseSocket
        | Member::ResponseStream
        | Member::HeadersSent
        | Member::SendDate
        | Member::SetSendDate
        | Member::StatusCode
        | Member::SetStatusCode
        | Member::WritableCorked
        | Member::WritableHighWaterMark
        | Member::WritableFinished
        | Member::WritableLength
        | Member::WritableObjectMode
        | Member::WritableNeedDrain
        | Member::StatusMessage
        | Member::SetStatusMessage
        | Member::SetTrailer
        | Member::AddTrailers
        | Member::GetHeader
        | Member::GetHeaderNames
        | Member::GetHeaders
        | Member::FlushHeaders
        | Member::WriteHead
        | Member::Cork
        | Member::Uncork
        | Member::Write
        | Member::End
        | Member::Destroy
        | Member::ResponseSetTimeout
        | Member::CreatePushResponse
        | Member::WriteContinue
        | Member::WriteInformation
        | Member::WriteEarlyHints
        | Member::StreamData
        | Member::StreamTrailers
        | Member::StreamEnd
        | Member::StreamError
        | Member::StreamAbortedRequest
        | Member::StreamCloseRequest
        | Member::StreamTimeout
        | Member::RequestPause
        | Member::RequestResume
        | Member::ResumeStream
        | Member::StreamDrain
        | Member::StreamCloseResponse
        | Member::StreamTrailersReady
        | Member::PushResponse
        | Member::SocketHas
        | Member::SocketGet
        | Member::SocketSet
        | Member::SocketPrototype => undefined_on_ok(flush_headers(c, this), undefined),
    }
}

/// The one-time warning for a status message, which HTTP/2 does not carry.
pub(super) fn warn_status_message(c: &mut Context<'_>) -> Result<(), RootedError> {
    warn_once(c, STATUS_MESSAGE_WARNING, |state| {
        &mut state.status_message_warned
    })
}

/// `res.setTrailer(name, value)`.
fn set_trailer(
    c: &mut Context<'_>,
    this: RootId,
    name: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let name = normalized_name(c, name)?;
    assert_valid_header(c, &name, value)?;
    let trailers = get_slot(c, this, Slot::Trailers)?;
    put(c, trailers, &name, value)
}

/// `res.addTrailers(headers)`: each entry is set as a trailer.
fn add_trailers(c: &mut Context<'_>, this: RootId, headers: RootId) -> Result<(), RootedError> {
    for key in c.enumerable_own_keys_rooted(headers, false, true)? {
        let value = c.get_property_rooted(headers, key)?;
        call_method(c, this, "setTrailer", &[key, value])?;
    }
    Ok(())
}

/// `res.getHeader(name)`.
fn get_header(c: &mut Context<'_>, this: RootId, name: RootId) -> Outcome {
    let name = normalized_name(c, name)?;
    let headers = get_slot(c, this, Slot::Headers)?;
    get(c, headers, &name)
}

/// `res.getHeaderNames()`: the names of the headers, as an array.
fn header_names(c: &mut Context<'_>, this: RootId) -> Outcome {
    let headers = get_slot(c, this, Slot::Headers)?;
    let keys = c.enumerable_own_keys_rooted(headers, false, true)?;
    c.array_rooted(&keys)
}

/// `res.hasHeader(name)`.
fn has_header(c: &mut Context<'_>, this: RootId, name: RootId) -> Outcome {
    let name = normalized_name(c, name)?;
    let headers = get_slot(c, this, Slot::Headers)?;
    let has = c.has_own_property_rooted(headers, &name)?;
    Ok(c.boolean(has))
}

/// `res.removeHeader(name)`: the date header is the send-date flag, not a stored header.
fn remove_header(c: &mut Context<'_>, this: RootId, name: RootId) -> Result<(), RootedError> {
    validate_string(c, name, "name")?;
    ensure_head_unsent(c, this)?;
    let name = normalized_name(c, name)?;
    if name == headers::DATE {
        let no = c.boolean(false);
        return set_state(c, this, "sendDate", no);
    }
    let headers = get_slot(c, this, Slot::Headers)?;
    let key = c.string_rooted(&name);
    c.delete_property_rooted(headers, key)?;
    Ok(())
}

/// `res.setHeader(name, value)` and `res.appendHeader(name, value)`: the name must be a
/// string and the head unsent before the header is written.
fn checked_header(
    c: &mut Context<'_>,
    this: RootId,
    name: RootId,
    value: RootId,
    write: fn(&mut Context<'_>, RootId, RootId, RootId) -> Result<(), RootedError>,
) -> Result<(), RootedError> {
    validate_string(c, name, "name")?;
    ensure_head_unsent(c, this)?;
    write(c, this, name, value)
}

/// `res.flushHeaders()`: sends the head once, unless the response is closed or already sent.
fn flush_headers(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let stream = stream(c, this)?;
    if !state_flag(c, this, "closed")? && !truthy_member(c, stream, "headersSent")? {
        let state = state(c, this)?;
        let status = get(c, state, "statusCode")?;
        call_method(c, this, "writeHead", &[status])?;
    }
    Ok(())
}

/// The lowercased name of a header argument.
pub(super) fn normalized_name(c: &mut Context<'_>, name: RootId) -> Result<String, RootedError> {
    let name = validate_string(c, name, "name")?;
    Ok(name.trim().to_lowercase())
}

/// Headers can change only before the head is sent.
pub(super) fn ensure_head_unsent(c: &mut Context<'_>, response: RootId) -> Result<(), RootedError> {
    let stream = stream(c, response)?;
    if truthy_member(c, stream, "headersSent")? {
        return Err(throw(c, Fault::HeadersSent, &[]));
    }
    Ok(())
}

/// `assertValidHeader(name, value)`.
pub(super) fn assert_valid_header(
    c: &mut Context<'_>,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    if name.is_empty() || name.contains(' ') {
        let name = c.string_rooted(name);
        let label = c.undefined();
        crate::modules::http_shared_vm::outgoing::validate_header_name(c, name, label)?;
        return Err(RootedError::host("invalid header name passed validation"));
    }
    if PSEUDO_HEADERS.contains(&name) {
        return Err(throw(c, Fault::PseudoheaderNotAllowed, &[]));
    }
    if is_nullish(c, value) {
        let shown = c.to_string(value)?;
        return Err(throw(c, Fault::InvalidHeaderValue, &[&shown, name]));
    }
    if !connection_header_allowed(c, name, value)? {
        warn_once(c, CONNECTION_HEADER_WARNING, |state| {
            &mut state.connection_header_warned
        })?;
    }
    Ok(())
}

/// Whether a `connection` header is one HTTP/2 keeps: only `trailers`.
fn connection_header_allowed(
    c: &mut Context<'_>,
    name: &str,
    value: RootId,
) -> Result<bool, RootedError> {
    Ok(name != CONNECTION || c.string_text(value)?.as_deref() == Some(TRAILERS))
}

/// The validation `kSetHeader` and `kAppendHeader` share; whether the header is kept.
fn checked_name(
    c: &mut Context<'_>,
    response: RootId,
    name: RootId,
    value: RootId,
) -> Result<Option<String>, RootedError> {
    let name = normalized_name(c, name)?;
    assert_valid_header(c, &name, value)?;
    if !connection_header_allowed(c, &name, value)? {
        return Ok(None);
    }
    if name.starts_with(':') {
        if !headers::is_valid_pseudo_header(&name) {
            return Err(throw(c, Fault::InvalidPseudoheader, &[&name]));
        }
    } else {
        let root = c.string_rooted(&name);
        if !crate::modules::http_shared_vm::outgoing::is_token(c, root)? {
            let label = c.undefined();
            if let Err(error) =
                crate::modules::http_shared_vm::outgoing::validate_header_name(c, root, label)
            {
                let error = error.exception.ok_or(error)?;
                call_method(c, response, "destroy", &[error])?;
            }
        }
    }
    Ok(Some(name))
}

/// `kSetHeader(name, value)`.
pub(super) fn set_header(
    c: &mut Context<'_>,
    response: RootId,
    name: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let Some(name) = checked_name(c, response, name, value)? else {
        return Ok(());
    };
    let headers = get_slot(c, response, Slot::Headers)?;
    put(c, headers, &name, value)
}

/// `kAppendHeader(name, value)`: a second value makes the header a list.
pub(super) fn append_header(
    c: &mut Context<'_>,
    response: RootId,
    name: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let Some(key) = checked_name(c, response, name, value)? else {
        return Ok(());
    };
    let headers = get_slot(c, response, Slot::Headers)?;
    let existing = get(c, headers, &key)?;
    if !c.truthy_rooted(existing)? {
        return call_method(c, response, "setHeader", &[name, value]).map(drop);
    }
    let list = if c.is_array_rooted(existing)? {
        existing
    } else {
        let list = c.array_rooted(&[existing])?;
        put(c, headers, &key, list)?;
        list
    };
    let values = if c.is_array_rooted(value)? {
        c.array_like_values_rooted(value)?
    } else {
        vec![value]
    };
    call_method(c, list, "push", &values).map(drop)
}
