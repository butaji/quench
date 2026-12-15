//! The response's writing members: the head (`writeHead`, `writeInformation`, early hints),
//! the body (`write`, `end`), and the push, cork and destroy calls.

use super::listeners::stream_close_response;
use super::response_headers::{
    append_header, assert_valid_header, normalized_name, set_header, warn_status_message,
};
use super::*;
use crate::modules::http2_shared_vm::faults::Fault;
use crate::modules::http2_shared_vm::{closure, throw, validate_function};
use crate::modules::js::is_nullish;
use crate::modules::stream_shared_vm::{next_tick, once, put_bool};

/// The group of this domain that answers `member`, or `None` when another domain does.
pub(super) fn route(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Option<Outcome> {
    match member {
        Member::WriteHead
        | Member::Write
        | Member::End
        | Member::WriteContinue
        | Member::WriteInformation
        | Member::WriteEarlyHints
        | Member::Cork
        | Member::Uncork
        | Member::Destroy
        | Member::ResponseSetTimeout
        | Member::CreatePushResponse => Some(response_writes(c, this, args, member)),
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
        | Member::HasHeader
        | Member::RemoveHeader
        | Member::SetHeader
        | Member::AppendHeader
        | Member::FlushHeaders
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

/// The response members that write its head, body, pushes and stream controls.
pub(super) fn response_writes(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::WriteHead => write_head(c, this, at(0), at(1), at(THIRD_ARGUMENT)),
        Member::Write => write(c, this, at(0), at(1), at(THIRD_ARGUMENT)),
        Member::End => end(c, this, at(0), at(1), at(THIRD_ARGUMENT)),
        Member::WriteContinue => {
            let status = c.number(STATUS_CONTINUE);
            call_method(c, this, "writeInformation", &[status])
        }
        Member::WriteInformation => write_information(c, this, at(0), at(1)),
        Member::WriteEarlyHints => write_early_hints(c, this, at(0)),
        Member::Cork | Member::Uncork => cork(c, this, member, undefined),
        Member::Destroy => destroy_response(c, this, at(0), undefined),
        Member::ResponseSetTimeout => {
            undefined_on_ok(set_stream_timeout(c, this, at(0), at(1)), undefined)
        }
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
        | Member::HasHeader
        | Member::RemoveHeader
        | Member::SetHeader
        | Member::AppendHeader
        | Member::FlushHeaders
        | Member::CreatePushResponse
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
        | Member::SocketPrototype => create_push_response(c, this, at(0), at(1)),
    }
}

/// `res.cork()` and `res.uncork()`: the same call on the stream.
fn cork(c: &mut Context<'_>, response: RootId, member: Member, undefined: RootId) -> Outcome {
    let name = if matches!(member, Member::Cork) {
        "cork"
    } else {
        "uncork"
    };
    let stream = stream(c, response)?;
    call_method(c, stream, name, &[])?;
    Ok(undefined)
}

/// `res.destroy(reason)`: once, on the stream.
fn destroy_response(
    c: &mut Context<'_>,
    response: RootId,
    reason: RootId,
    undefined: RootId,
) -> Outcome {
    if state_flag(c, response, "destroyed")? {
        return Ok(undefined);
    }
    let yes = c.boolean(true);
    set_state(c, response, "destroyed", yes)?;
    let stream = stream(c, response)?;
    call_method(c, stream, "destroy", &[reason])?;
    Ok(undefined)
}

/// `res.createPushResponse(headers, callback)`: pushes a stream, or answers `callback` with an
/// error once the response is closed.
fn create_push_response(
    c: &mut Context<'_>,
    response: RootId,
    headers: RootId,
    callback: RootId,
) -> Outcome {
    validate_function(c, callback, "callback")?;
    if state_flag(c, response, "closed")? {
        let error = Fault::InvalidStream.error(c, &[])?;
        next_tick(c, callback, &[error])?;
        return Ok(c.undefined());
    }
    let stream = stream(c, response)?;
    let options = c.object_rooted()?;
    let answer = closure(c, Member::PushResponse, &[callback])?;
    call_method(c, stream, "pushStream", &[headers, options, answer])?;
    Ok(c.undefined())
}

/// `res.writeHead(statusCode, statusMessage, headers)`.
fn write_head(
    c: &mut Context<'_>,
    response: RootId,
    status: RootId,
    message: RootId,
    headers: RootId,
) -> Outcome {
    let stream = stream(c, response)?;
    if state_flag(c, response, "closed")?
        || truthy_member(c, stream, "destroyed")?
        || truthy_member(c, stream, "closed")?
    {
        return Ok(response);
    }
    if truthy_member(c, stream, "headersSent")? {
        return Err(throw(c, Fault::HeadersSent, &[]));
    }
    if c.string_text(message)?.is_some() {
        warn_status_message(c)?;
    }
    let headers = if is_undefined(c, headers) && c.is_object_rooted(message)? {
        message
    } else {
        headers
    };
    apply_head_headers(c, response, headers)?;
    set_state(c, response, "statusCode", status)?;
    begin_send(c, response)?;
    Ok(response)
}

/// The `headers` of `writeHead`: a list of pairs, a flat list of alternating names and values,
/// or an object. Each replaces the response's header of that name.
fn apply_head_headers(
    c: &mut Context<'_>,
    response: RootId,
    headers: RootId,
) -> Result<(), RootedError> {
    if c.is_array_rooted(headers)? {
        let pairs = header_pairs(c, headers)?;
        for &(name, _) in &pairs {
            call_method(c, response, "removeHeader", &[name])?;
        }
        for (name, value) in pairs {
            append_header(c, response, name, value)?;
        }
    } else if c.is_object_rooted(headers)? {
        for key in c.enumerable_own_keys_rooted(headers, false, true)? {
            let value = c.get_property_rooted(headers, key)?;
            set_header(c, response, key, value)?;
        }
    }
    Ok(())
}

/// The `(name, value)` pairs of a header array: either pair tuples, or a flat list whose length
/// is even.
fn header_pairs(
    c: &mut Context<'_>,
    headers: RootId,
) -> Result<Vec<(RootId, RootId)>, RootedError> {
    let values = c.array_like_values_rooted(headers)?;
    let tuples = match values.first() {
        Some(&first) => c.is_array_rooted(first)?,
        None => false,
    };
    if tuples {
        let mut pairs = Vec::new();
        for tuple in values {
            let name = get(c, tuple, "0")?;
            let value = get(c, tuple, "1")?;
            pairs.push((name, value));
        }
        return Ok(pairs);
    }
    if values.len() % headers::PAIR != 0 {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            headers,
            "headers",
            "is invalid",
        )?);
    }
    Ok(values
        .chunks(headers::PAIR)
        .map(|pair| (pair[0], pair[1]))
        .collect())
}

/// `kBeginSend()`.
fn begin_send(c: &mut Context<'_>, response: RootId) -> Result<(), RootedError> {
    let state = state(c, response)?;
    let headers = get_slot(c, response, Slot::Headers)?;
    let status = get(c, state, "statusCode")?;
    put(c, headers, headers::STATUS, status)?;
    let options = c.object_rooted()?;
    let ending = get(c, state, "ending")?;
    put(c, options, "endStream", ending)?;
    put_bool(c, options, "waitForTrailers", true)?;
    let send_date = get(c, state, "sendDate")?;
    put(c, options, "sendDate", send_date)?;
    let stream = stream(c, response)?;
    call_method(c, stream, "respond", &[headers, options]).map(drop)
}

/// Sends the head with the response's status unless the stream has sent it.
fn send_unsent_head(
    c: &mut Context<'_>,
    response: RootId,
    stream: RootId,
) -> Result<(), RootedError> {
    if truthy_member(c, stream, "headersSent")? {
        return Ok(());
    }
    let state = state(c, response)?;
    let status = get(c, state, "statusCode")?;
    call_method(c, response, "writeHead", &[status])?;
    Ok(())
}

/// `res.write(chunk, encoding, cb)`.
fn write(
    c: &mut Context<'_>,
    response: RootId,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
) -> Outcome {
    let (encoding, callback) = if c.is_callable_rooted(encoding)? {
        (c.string_rooted("utf8"), encoding)
    } else {
        (encoding, callback)
    };
    let fault = if state_flag(c, response, "ending")? {
        Some(Fault::StreamWriteAfterEnd)
    } else if state_flag(c, response, "closed")? {
        Some(Fault::InvalidStream)
    } else if state_flag(c, response, "destroyed")? {
        return Ok(c.boolean(false));
    } else {
        None
    };
    if let Some(fault) = fault {
        let error = fault.error(c, &[])?;
        if c.is_callable_rooted(callback)? {
            next_tick(c, callback, &[error])?;
        }
        call_method(c, response, "destroy", &[error])?;
        return Ok(c.boolean(false));
    }
    let stream = stream(c, response)?;
    send_unsent_head(c, response, stream)?;
    call_method(c, stream, "write", &[chunk, encoding, callback])
}

/// `res.end(chunk, encoding, cb)`.
fn end(
    c: &mut Context<'_>,
    response: RootId,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
) -> Outcome {
    let stream = stream(c, response)?;
    let (chunk, encoding, callback) = end_arguments(c, chunk, encoding, callback)?;
    let head = truthy_member(c, stream, "headRequest")?;
    let finished = state_flag(c, response, "closed")? || state_flag(c, response, "ending")?;
    if finished && head == state_flag(c, response, "headRequest")? {
        if c.is_callable_rooted(callback)? {
            next_tick(c, callback, &[])?;
        }
        return Ok(response);
    }
    if !is_nullish(c, chunk) {
        call_method(c, response, "write", &[chunk, encoding])?;
    }
    let head_value = c.boolean(head);
    set_state(c, response, "headRequest", head_value)?;
    let yes = c.boolean(true);
    set_state(c, response, "ending", yes)?;
    once_finished(c, response, stream, callback)?;
    send_unsent_head(c, response, stream)?;
    if state_flag(c, response, "closed")? || truthy_member(c, stream, "destroyed")? {
        stream_close_response(c, stream)?;
    } else {
        call_method(c, stream, "end", &[])?;
    }
    Ok(response)
}

/// `end(chunk, encoding, callback)` may pass the callback as the chunk or the encoding.
fn end_arguments(
    c: &mut Context<'_>,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    if c.is_callable_rooted(chunk)? {
        return Ok((c.null(), encoding, chunk));
    }
    if c.is_callable_rooted(encoding)? {
        return Ok((chunk, c.string_rooted("utf8"), encoding));
    }
    Ok((chunk, encoding, callback))
}

/// The end callback runs on `finish`: of the response once its stream has ended, else of the
/// stream.
fn once_finished(
    c: &mut Context<'_>,
    response: RootId,
    stream: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if !c.is_callable_rooted(callback)? {
        return Ok(());
    }
    let target = if truthy_member(c, stream, "writableEnded")? {
        response
    } else {
        stream
    };
    once(c, target, "finish", callback)?;
    Ok(())
}

/// `res.writeEarlyHints(hints)`.
fn write_early_hints(c: &mut Context<'_>, response: RootId, hints: RootId) -> Outcome {
    if !c.is_object_rooted(hints)? || c.is_array_rooted(hints)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, hints, "hints", "Object",
        )?);
    }
    let link = get(c, hints, "link")?;
    let link = link_header_value(c, link)?;
    let headers = c.null_object_rooted()?;
    for key in c.enumerable_own_keys_rooted(hints, false, true)? {
        if c.string_text(key)?.as_deref() == Some("link") {
            continue;
        }
        let value = c.get_property_rooted(hints, key)?;
        let name = normalized_name(c, key)?;
        assert_valid_header(c, &name, value)?;
        let root = c.string_rooted(&name);
        let label = c.undefined();
        crate::modules::http_shared_vm::outgoing::validate_header_name(c, root, label)?;
        put(c, headers, &name, value)?;
    }
    if link.is_empty() {
        return Ok(c.boolean(false));
    }
    let link = c.string_rooted(&link);
    put(c, headers, "Link", link)?;
    let status = c.number(STATUS_EARLY_HINTS);
    call_method(c, response, "writeInformation", &[status, headers])
}

/// `res.writeInformation(statusCode, headers)`: an informational head, unless the final
/// head was sent or the response closed.
fn write_information(
    c: &mut Context<'_>,
    response: RootId,
    status: RootId,
    given: RootId,
) -> Outcome {
    let code = c.rooted_value(status).and_then(|value| value.as_number());
    if !code.is_some_and(|code| INFORMATIONAL.contains(&code) && code != STATUS_SWITCHING_PROTOCOLS)
    {
        let shown = c.to_string(status)?;
        return Err(throw(c, Fault::StatusInvalid, &[&shown]));
    }
    let stream = stream(c, response)?;
    if truthy_member(c, stream, "headersSent")? || state_flag(c, response, "closed")? {
        return Ok(c.boolean(false));
    }
    let headers = c.null_object_rooted()?;
    if !is_nullish(c, given) {
        if !c.is_object_rooted(given)? || c.is_array_rooted(given)? {
            return Err(crate::modules::util_shared_vm::argument_type_error(
                c, given, "headers", "Object",
            )?);
        }
        for key in c.enumerable_own_keys_rooted(given, false, true)? {
            let value = c.get_property_rooted(given, key)?;
            c.set_property_rooted(headers, key, value, headers)?;
        }
    }
    put(c, headers, headers::STATUS, status)?;
    call_method(c, stream, "additionalHeaders", &[headers])?;
    Ok(c.boolean(true))
}

/// `validateLinkHeaderValue(hints.link)`: one value, or a list joined with `, `.
fn link_header_value(c: &mut Context<'_>, link: RootId) -> Result<String, RootedError> {
    if let Some(text) = c.string_text(link)? {
        return Ok(text);
    }
    if c.is_array_rooted(link)? {
        let mut parts = Vec::new();
        for value in c.array_like_values_rooted(link)? {
            match c.string_text(value)? {
                Some(text) => parts.push(text),
                None => break,
            }
        }
        if parts.len() == c.array_like_values_rooted(link)?.len() {
            return Ok(parts.join(", "));
        }
    }
    Err(crate::modules::util_shared_vm::argument_value_error(
        c,
        link,
        "hints.link",
        "must be an array or string of format \"</styles.css>; rel=preload; as=style\"",
    )?)
}
