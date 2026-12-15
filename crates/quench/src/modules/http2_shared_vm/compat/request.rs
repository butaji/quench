//! The request side of the compatibility API: `Http2ServerRequest`'s slots, message fields
//! and lifecycle, and its construction over the stream.

use super::*;
use crate::modules::http2_shared_vm::{assign, closure, slot_truthy};
use crate::modules::stream_shared_vm::{next_tick, on, put_bool, truthy_member};
use crate::modules::util_shared_vm::validate_string;

/// The group of this domain that answers `member`, or `None` when another domain does.
pub(super) fn route(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Option<Outcome> {
    match member {
        Member::RequestAborted
        | Member::RequestHeaders
        | Member::RequestRawHeaders
        | Member::RequestTrailers
        | Member::RequestRawTrailers
        | Member::RequestStream
        | Member::ResponseStream
        | Member::RequestComplete
        | Member::RequestSocket => Some(request_slots(c, this, member)),
        Member::Method
        | Member::SetMethod
        | Member::Authority
        | Member::Scheme
        | Member::Url
        | Member::SetUrl
        | Member::HttpVersionMajor
        | Member::HttpVersionMinor
        | Member::HttpVersion => Some(request_message(c, this, args, member)),
        Member::RequestConstruct
        | Member::RequestRead
        | Member::RequestSetTimeout
        | Member::RequestPause
        | Member::RequestResume => Some(request_lifecycle(c, this, args, member)),
        Member::ResponseConstruct
        | Member::Header
        | Member::WritableEnded
        | Member::ResponseSocket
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

/// The request members that read the request's slots or its stream.
pub(super) fn request_slots(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    match member {
        Member::RequestAborted => get_slot(c, this, Slot::Aborted),
        Member::RequestHeaders => get_slot(c, this, Slot::Headers),
        Member::RequestRawHeaders => get_slot(c, this, Slot::RawHeaders),
        Member::RequestTrailers => get_slot(c, this, Slot::Trailers),
        Member::RequestRawTrailers => get_slot(c, this, Slot::RawTrailers),
        Member::RequestStream | Member::ResponseStream => stream(c, this),
        Member::RequestSocket => {
            let stream = stream(c, this)?;
            socket_of(c, stream)
        }
        Member::RequestConstruct
        | Member::RequestComplete
        | Member::HttpVersionMajor
        | Member::HttpVersionMinor
        | Member::HttpVersion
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
        | Member::ResumeStream
        | Member::StreamDrain
        | Member::StreamCloseResponse
        | Member::StreamTrailersReady
        | Member::PushResponse
        | Member::SocketHas
        | Member::SocketGet
        | Member::SocketSet
        | Member::SocketPrototype => request_complete(c, this),
    }
}

/// `req.complete`: the request was aborted, ended or closed, or its stream was destroyed.
fn request_complete(c: &mut Context<'_>, this: RootId) -> Outcome {
    let stream = stream(c, this)?;
    let complete = slot_truthy(c, this, Slot::Aborted)?
        || truthy_member(c, this, "readableEnded")?
        || state_flag(c, this, "closed")?
        || truthy_member(c, stream, "destroyed")?;
    Ok(c.boolean(complete))
}

/// The request members of the message head: method, authority, scheme, url and version.
pub(super) fn request_message(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::Method => request_header(c, this, headers::METHOD),
        Member::SetMethod => undefined_on_ok(set_method(c, this, at(0)), undefined),
        Member::Authority => {
            let headers = get_slot(c, this, Slot::Headers)?;
            headers::authority(c, headers)
        }
        Member::Scheme => request_header(c, this, headers::SCHEME),
        Member::Url => request_header(c, this, headers::PATH),
        Member::SetUrl => undefined_on_ok(set_url(c, this, at(0)), undefined),
        Member::HttpVersionMajor => Ok(c.number(HTTP_VERSION_MAJOR)),
        Member::HttpVersionMinor => Ok(c.number(HTTP_VERSION_MINOR)),
        Member::RequestConstruct
        | Member::RequestAborted
        | Member::RequestComplete
        | Member::RequestStream
        | Member::RequestHeaders
        | Member::RequestRawHeaders
        | Member::RequestTrailers
        | Member::RequestRawTrailers
        | Member::HttpVersion
        | Member::RequestSocket
        | Member::RequestRead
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
        | Member::ResumeStream
        | Member::StreamDrain
        | Member::StreamCloseResponse
        | Member::StreamTrailersReady
        | Member::PushResponse
        | Member::SocketHas
        | Member::SocketGet
        | Member::SocketSet
        | Member::SocketPrototype => Ok(c.string_rooted(HTTP_VERSION)),
    }
}

/// One field of the request's headers.
fn request_header(c: &mut Context<'_>, this: RootId, name: &str) -> Outcome {
    let headers = get_slot(c, this, Slot::Headers)?;
    get(c, headers, name)
}

/// `req.method = value`: a nonblank method, written to the headers.
fn set_method(c: &mut Context<'_>, this: RootId, value: RootId) -> Result<(), RootedError> {
    let method = validate_string(c, value, "method")?;
    if method.trim().is_empty() {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            value,
            "method",
            "is invalid",
        )?);
    }
    let headers = get_slot(c, this, Slot::Headers)?;
    put(c, headers, headers::METHOD, value)
}

/// `req.url = value`: the headers' path.
fn set_url(c: &mut Context<'_>, this: RootId, value: RootId) -> Result<(), RootedError> {
    let headers = get_slot(c, this, Slot::Headers)?;
    put(c, headers, headers::PATH, value)
}

/// The request members that run its lifecycle: construction, reads, timeouts and the pause
/// and resume of its stream.
pub(super) fn request_lifecycle(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::RequestConstruct => {
            construct_request(
                c,
                this,
                at(0),
                at(1),
                at(THIRD_ARGUMENT),
                at(FOURTH_ARGUMENT),
            )?;
            Ok(undefined)
        }
        Member::RequestRead => request_read(c, this, undefined),
        Member::RequestSetTimeout => {
            set_stream_timeout(c, this, at(0), at(1))?;
            Ok(this)
        }
        Member::RequestAborted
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
        | Member::Method
        | Member::SetMethod
        | Member::Authority
        | Member::Scheme
        | Member::Url
        | Member::SetUrl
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
        | Member::ResumeStream
        | Member::StreamDrain
        | Member::StreamCloseResponse
        | Member::StreamTrailersReady
        | Member::PushResponse
        | Member::SocketHas
        | Member::SocketGet
        | Member::SocketSet
        | Member::SocketPrototype => request_pause_or_resume(c, this, member),
    }
}

/// `req._read()`: the first read listens for the stream's data, later ones resume the stream.
fn request_read(c: &mut Context<'_>, this: RootId, undefined: RootId) -> Outcome {
    let stream = stream(c, this)?;
    if !state_flag(c, this, "didRead")? {
        let yes = c.boolean(true);
        set_state(c, this, "didRead", yes)?;
        let listener = closure(c, Member::StreamData, &[])?;
        on(c, stream, "data", listener)?;
    } else {
        let resume = closure(c, Member::ResumeStream, &[stream])?;
        next_tick(c, resume, &[])?;
    }
    Ok(undefined)
}

/// `req.pause()` and `req.resume()`: the same call on the stream.
fn request_pause_or_resume(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    let name = if matches!(member, Member::RequestPause) {
        "pause"
    } else {
        "resume"
    };
    let stream = stream(c, this)?;
    call_method(c, stream, name, &[])?;
    Ok(c.undefined())
}

/// `new Http2ServerRequest(stream, headers, options, rawHeaders)`: a Readable over the
/// stream's data, whose state and slots are set before it listens to the stream.
fn construct_request(
    c: &mut Context<'_>,
    this: RootId,
    stream: RootId,
    headers: RootId,
    options: RootId,
    raw: RootId,
) -> Result<(), RootedError> {
    let readable_options = c.object_rooted()?;
    put_bool(c, readable_options, "autoDestroy", false)?;
    assign(c, readable_options, options)?;
    let stream_module = crate::modules::stream_shared_vm::module(c)?;
    let readable = get(c, stream_module, "Readable")?;
    c.call_rooted(readable, this, &[readable_options])?;
    let no = c.boolean(false);
    init_request_slots(c, this, stream, [headers, raw], no)?;
    listen_request_stream(c, this, stream)
}

/// The request's state and slots: its headers, raw headers, fresh trailers and the stream.
fn init_request_slots(
    c: &mut Context<'_>,
    this: RootId,
    stream: RootId,
    [headers, raw]: [RootId; 2],
    no: RootId,
) -> Result<(), RootedError> {
    let state = c.object_rooted()?;
    put(c, state, "closed", no)?;
    put(c, state, "didRead", no)?;
    put_slot(c, this, Slot::CompatState, state)?;
    put_slot(c, this, Slot::Headers, headers)?;
    put_slot(c, this, Slot::RawHeaders, raw)?;
    let trailers = c.object_rooted()?;
    put_slot(c, this, Slot::Trailers, trailers)?;
    let raw_trailers = c.array_rooted(&[])?;
    put_slot(c, this, Slot::RawTrailers, raw_trailers)?;
    put_slot(c, this, Slot::Stream, stream)?;
    put_slot(c, this, Slot::Aborted, no)?;
    put_slot(c, stream, Slot::Request, this)
}

/// The stream's events and the request's own pause and resume feed the request.
fn listen_request_stream(
    c: &mut Context<'_>,
    this: RootId,
    stream: RootId,
) -> Result<(), RootedError> {
    let yes = c.boolean(true);
    for (event, member, captures) in [
        ("trailers", Member::StreamTrailers, None),
        ("end", Member::StreamEnd, None),
        ("error", Member::StreamError, None),
        ("aborted", Member::StreamAbortedRequest, None),
        ("close", Member::StreamCloseRequest, None),
        ("timeout", Member::StreamTimeout, Some(yes)),
    ] {
        let captures: Vec<RootId> = captures.into_iter().collect();
        let listener = closure(c, member, &captures)?;
        on(c, stream, event, listener)?;
    }
    let pause = closure(c, Member::RequestPause, &[])?;
    on(c, this, "pause", pause)?;
    let resume = closure(c, Member::RequestResume, &[])?;
    on(c, this, "resume", resume)
}
