//! The stream listeners of the request and of the response: the stream events that feed the
//! request's readable side or settle the response, and the push callback.

use super::*;
use crate::modules::host_members::captured;

/// The group of this domain that answers `member`, or `None` when another domain does.
pub(super) fn route(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Option<Outcome> {
    match member {
        Member::StreamData
        | Member::StreamTrailers
        | Member::StreamEnd
        | Member::StreamError
        | Member::StreamAbortedRequest
        | Member::StreamCloseRequest
        | Member::StreamTimeout => Some(request_listeners(c, this, args, member)),
        Member::StreamDrain
        | Member::StreamCloseResponse
        | Member::StreamTrailersReady
        | Member::ResumeStream
        | Member::PushResponse => Some(response_listeners(c, this, args, member)),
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
        | Member::RequestPause
        | Member::RequestResume
        | Member::SocketHas
        | Member::SocketGet
        | Member::SocketSet
        | Member::SocketPrototype => None,
    }
}

/// The stream events the request listens to: data, trailers, end, error, abort, close and
/// timeout.
pub(super) fn request_listeners(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::StreamData => undefined_on_ok(stream_data(c, this, at(0)), undefined),
        Member::StreamTrailers => undefined_on_ok(
            stream_trailers(c, this, at(0), at(THIRD_ARGUMENT)),
            undefined,
        ),
        Member::StreamEnd => undefined_on_ok(stream_end(c, this), undefined),
        Member::StreamError => Ok(undefined),
        Member::StreamAbortedRequest => undefined_on_ok(stream_aborted(c, this), undefined),
        Member::StreamCloseRequest => undefined_on_ok(stream_close_request(c, this), undefined),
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
        | Member::SocketPrototype => stream_timeout(c, this),
    }
}

/// The stream events the response listens to: drain, close, trailers ready, resume, and the
/// push callback.
pub(super) fn response_listeners(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::StreamDrain => undefined_on_ok(stream_drain(c, this), undefined),
        Member::StreamCloseResponse => undefined_on_ok(stream_close_response(c, this), undefined),
        Member::StreamTrailersReady => undefined_on_ok(stream_trailers_ready(c, this), undefined),
        Member::ResumeStream => resume_stream(c, undefined),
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
        | Member::PushResponse
        | Member::SocketHas
        | Member::SocketGet
        | Member::SocketSet
        | Member::SocketPrototype => push_response(c, at(0), at(1), undefined),
    }
}

/// `onStreamData(chunk)`: the chunk goes to the request, and the stream pauses when it is full.
fn stream_data(c: &mut Context<'_>, this: RootId, chunk: RootId) -> Result<(), RootedError> {
    let request = get_slot(c, this, Slot::Request)?;
    if c.is_object_rooted(request)? {
        let pushed = call_method(c, request, "push", &[chunk])?;
        if !c.truthy_rooted(pushed)? {
            call_method(c, this, "pause", &[])?;
        }
    }
    Ok(())
}

/// `onStreamTrailers(trailers, raw)`: the trailers and their raw list reach the request.
fn stream_trailers(
    c: &mut Context<'_>,
    this: RootId,
    source: RootId,
    raw_values: RootId,
) -> Result<(), RootedError> {
    let request = get_slot(c, this, Slot::Request)?;
    if c.is_object_rooted(request)? {
        let trailers = get_slot(c, request, Slot::Trailers)?;
        for key in c.enumerable_own_keys_rooted(source, false, true)? {
            let value = c.get_property_rooted(source, key)?;
            c.set_property_rooted(trailers, key, value, trailers)?;
        }
        let raw = get_slot(c, request, Slot::RawTrailers)?;
        let values = c.array_like_values_rooted(raw_values)?;
        call_method(c, raw, "push", &values)?;
    }
    Ok(())
}

/// `onStreamEnd()`: the request's readable side ends.
fn stream_end(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let request = get_slot(c, this, Slot::Request)?;
    if c.is_object_rooted(request)? {
        let null = c.null();
        call_method(c, request, "push", &[null])?;
    }
    Ok(())
}

/// `onStreamAbortedRequest()`: the request is aborted once, and says so.
fn stream_aborted(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let request = get_slot(c, this, Slot::Request)?;
    if c.is_object_rooted(request)? && !state_flag(c, request, "closed")? {
        let yes = c.boolean(true);
        put_slot(c, request, Slot::Aborted, yes)?;
        emit(c, request, "aborted", &[])?;
    }
    Ok(())
}

/// `onStreamTimeout()`: the timeout reaches the request or the response, as the captured
/// flag says.
fn stream_timeout(c: &mut Context<'_>, this: RootId) -> Outcome {
    let [which] = captured(c)?;
    let slot = if c.truthy_rooted(which)? {
        Slot::Request
    } else {
        Slot::Response
    };
    let target = get_slot(c, this, slot)?;
    if c.is_object_rooted(target)? {
        emit(c, target, "timeout", &[])?;
    }
    Ok(c.undefined())
}

/// `onStreamCloseRequest()`.
pub(super) fn stream_close_request(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let request = get_slot(c, stream, Slot::Request)?;
    if !c.is_object_rooted(request)? {
        return Ok(());
    }
    let yes = c.boolean(true);
    set_state(c, request, "closed", yes)?;
    let null = c.null();
    call_method(c, request, "push", &[null])?;
    let readable_state = get(c, request, "_readableState")?;
    if !state_flag(c, request, "didRead")? && !truthy_member(c, readable_state, "resumeScheduled")?
    {
        call_method(c, request, "resume", &[])?;
    }
    let undefined = c.undefined();
    put_slot(c, stream, Slot::Request, undefined)?;
    emit(c, request, "close", &[]).map(drop)
}

/// `onStreamCloseResponse()`.
pub(super) fn stream_close_response(
    c: &mut Context<'_>,
    stream: RootId,
) -> Result<(), RootedError> {
    let response = get_slot(c, stream, Slot::Response)?;
    if !c.is_object_rooted(response)? {
        return Ok(());
    }
    let head = truthy_member(c, stream, "headRequest")?;
    if head != state_flag(c, response, "headRequest")? {
        return Ok(());
    }
    let yes = c.boolean(true);
    set_state(c, response, "closed", yes)?;
    let undefined = c.undefined();
    put_slot(c, stream, Slot::Response, undefined)?;
    emit(c, response, "finish", &[])?;
    emit(c, response, "close", &[]).map(drop)
}

/// `onStreamDrain()`: the response's `drain` event.
fn stream_drain(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let response = get_slot(c, this, Slot::Response)?;
    if c.is_object_rooted(response)? {
        emit(c, response, "drain", &[])?;
    }
    Ok(())
}

/// `onStreamTrailersReady()`: the response's trailers are sent.
fn stream_trailers_ready(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let response = get_slot(c, this, Slot::Response)?;
    let trailers = get_slot(c, response, Slot::Trailers)?;
    call_method(c, this, "sendTrailers", &[trailers])?;
    Ok(())
}

/// The stream resumes, from a read that found the request already read.
fn resume_stream(c: &mut Context<'_>, undefined: RootId) -> Outcome {
    let [stream] = captured(c)?;
    call_method(c, stream, "resume", &[])?;
    Ok(undefined)
}

/// `createPushResponse`'s `pushStream` callback: the error is passed on, or the callback
/// receives the new response.
fn push_response(c: &mut Context<'_>, error: RootId, stream: RootId, undefined: RootId) -> Outcome {
    let [callback] = captured(c)?;
    if c.truthy_rooted(error)? {
        return c.call_rooted(callback, undefined, &[error]);
    }
    let class = class(c, Class::Http2ServerResponse)?;
    let response = c.construct_rooted(class, class, &[stream])?;
    let null = c.null();
    c.call_rooted(callback, undefined, &[null, response])
}
