//! The response's state: its status, send date, socket and the stream properties it forwards,
//! and its construction over the stream.

use super::*;
use crate::modules::http2_shared_vm::faults::Fault;
use crate::modules::http2_shared_vm::{closure, number_text, throw};
use crate::modules::stream_shared_vm::on;

/// The group of this domain that answers `member`, or `None` when another domain does.
pub(super) fn route(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Option<Outcome> {
    match member {
        Member::ResponseConstruct
        | Member::Header
        | Member::HeadersSent
        | Member::WritableEnded
        | Member::ResponseSocket
        | Member::SendDate
        | Member::SetSendDate
        | Member::StatusCode
        | Member::SetStatusCode
        | Member::WritableCorked
        | Member::WritableHighWaterMark
        | Member::WritableFinished
        | Member::WritableLength
        | Member::WritableObjectMode
        | Member::WritableNeedDrain => Some(response_state(c, this, args, member)),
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
        | Member::ResponseStream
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
        | Member::SocketPrototype => None,
    }
}

/// The response members that answer its state, its status and the stream properties it
/// forwards.
pub(super) fn response_state(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::ResponseConstruct => {
            undefined_on_ok(construct_response(c, this, at(0), at(1)), undefined)
        }
        Member::Header | Member::HeadersSent => forward(c, this, "headersSent"),
        Member::WritableEnded => state_read(c, this, "ending"),
        Member::SendDate => state_read(c, this, "sendDate"),
        Member::SetSendDate => undefined_on_ok(set_send_date(c, this, at(0)), undefined),
        Member::StatusCode => state_read(c, this, "statusCode"),
        Member::SetStatusCode => undefined_on_ok(set_status_code(c, this, at(0)), undefined),
        Member::ResponseSocket => response_socket(c, this),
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
        | Member::ResponseStream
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
        | Member::SocketPrototype => forward(c, this, forwarded_property(member)),
    }
}

/// `res.<property>` for a writable property the stream owns.
fn forward(c: &mut Context<'_>, response: RootId, name: &str) -> Outcome {
    let stream = stream(c, response)?;
    get(c, stream, name)
}

/// The stream property a forwarded `res.writable*` member reads.
fn forwarded_property(member: Member) -> &'static str {
    match member {
        Member::WritableCorked => "writableCorked",
        Member::WritableHighWaterMark => "writableHighWaterMark",
        Member::WritableFinished => "writableFinished",
        Member::WritableLength => "writableLength",
        Member::WritableObjectMode => "writableObjectMode",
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
        | Member::SocketPrototype => "writableNeedDrain",
    }
}

/// A property of the response's state.
fn state_read(c: &mut Context<'_>, response: RootId, name: &str) -> Outcome {
    let state = state(c, response)?;
    get(c, state, name)
}

/// `res.socket`: the stream's socket while the response is open.
fn response_socket(c: &mut Context<'_>, response: RootId) -> Outcome {
    if state_flag(c, response, "closed")? {
        return Ok(c.undefined());
    }
    let stream = stream(c, response)?;
    socket_of(c, stream)
}

/// `res.sendDate = value`.
fn set_send_date(c: &mut Context<'_>, response: RootId, value: RootId) -> Result<(), RootedError> {
    let value = c.truthy_rooted(value)?;
    let value = c.boolean(value);
    set_state(c, response, "sendDate", value)
}

/// `res.statusCode = code`: an integer status outside the informational range and inside
/// 100..=599.
fn set_status_code(c: &mut Context<'_>, response: RootId, code: RootId) -> Result<(), RootedError> {
    let code = f64::from(c.to_number(code)? as i32);
    if INFORMATIONAL.contains(&code) {
        return Err(throw(c, Fault::InfoStatusNotAllowed, &[]));
    }
    if !STATUS_RANGE.contains(&code) {
        return Err(throw(c, Fault::StatusInvalid, &[&number_text(code)]));
    }
    let code = c.number(code);
    set_state(c, response, "statusCode", code)
}

/// `new Http2ServerResponse(stream, options)`: a Stream whose state and slots are set before
/// it listens to its stream.
fn construct_response(
    c: &mut Context<'_>,
    this: RootId,
    stream: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let stream_module = crate::modules::stream_shared_vm::module(c)?;
    let base = get(c, stream_module, "Stream")?;
    c.call_rooted(base, this, &[options])?;
    let no = c.boolean(false);
    let yes = c.boolean(true);
    init_response_slots(c, this, stream, no, yes)?;
    put(c, this, "writable", yes)?;
    let request = get_slot(c, stream, Slot::Request)?;
    put(c, this, "req", request)?;
    listen_response_stream(c, stream, no)
}

/// The response's state (its flags, send date and status), headers, trailers and stream.
fn init_response_slots(
    c: &mut Context<'_>,
    this: RootId,
    stream: RootId,
    no: RootId,
    yes: RootId,
) -> Result<(), RootedError> {
    let state = c.object_rooted()?;
    for name in ["closed", "ending", "destroyed", "headRequest"] {
        put(c, state, name, no)?;
    }
    put(c, state, "sendDate", yes)?;
    put_number(c, state, "statusCode", STATUS_OK)?;
    put_slot(c, this, Slot::CompatState, state)?;
    let headers = c.null_object_rooted()?;
    put_slot(c, this, Slot::Headers, headers)?;
    let trailers = c.null_object_rooted()?;
    put_slot(c, this, Slot::Trailers, trailers)?;
    put_slot(c, this, Slot::Stream, stream)?;
    put_slot(c, stream, Slot::Response, this)
}

/// The stream's events feed the response: drain, aborted, close, wantTrailers and timeout.
fn listen_response_stream(
    c: &mut Context<'_>,
    stream: RootId,
    no: RootId,
) -> Result<(), RootedError> {
    let no_op = closure(c, Member::StreamError, &[])?;
    for (event, listener) in [
        ("drain", closure(c, Member::StreamDrain, &[])?),
        ("aborted", no_op),
        ("close", closure(c, Member::StreamCloseResponse, &[])?),
        (
            "wantTrailers",
            closure(c, Member::StreamTrailersReady, &[])?,
        ),
        ("timeout", closure(c, Member::StreamTimeout, &[no])?),
    ] {
        on(c, stream, event, listener)?;
    }
    Ok(())
}
