//! The HTTP/1-style compatibility API (lib/internal/http2/compat.js): `Http2ServerRequest`,
//! a Readable fed by its stream's data, and `Http2ServerResponse`, a Stream writing its
//! stream with headers gathered until the head is sent.

use super::headers;
use super::{
    cached_socket_proxy, class, class_methods, emit_warning, get_slot, proxy_handler, put_slot,
    set_class, with_state, Class, Slot,
};
use crate::modules::host_members::{accessors, constructor, members};
use crate::modules::js::{
    call_method, get, is_undefined, put, Context, Outcome, FOURTH_ARGUMENT, THIRD_ARGUMENT,
};
use crate::modules::stream_shared_vm::{emit, put_number, truthy_member};
use quench_runtime::{RootId, RootedError};

#[path = "compat/dispatch.rs"]
mod dispatch;
#[path = "compat/listeners.rs"]
mod listeners;
#[path = "compat/request.rs"]
mod request;
#[path = "compat/response.rs"]
mod response;
#[path = "compat/response_head.rs"]
mod response_head;
#[path = "compat/response_headers.rs"]
mod response_headers;
#[path = "compat/socket.rs"]
mod socket;

pub(crate) use dispatch::member;

/// The HTTP version a compatibility request reports.
const HTTP_VERSION_MAJOR: f64 = 2.0;
const HTTP_VERSION_MINOR: f64 = 0.0;
const HTTP_VERSION: &str = "2.0";
pub(crate) const STATUS_OK: f64 = 200.0;
pub(crate) const STATUS_CONTINUE: f64 = 100.0;
const STATUS_EARLY_HINTS: f64 = 103.0;
pub(crate) const STATUS_SWITCHING_PROTOCOLS: f64 = 101.0;
const STATUS_EXPECTATION_FAILED: f64 = 417.0;
const STATUS_METHOD_NOT_ALLOWED: f64 = 405.0;
pub(crate) const INFORMATIONAL: std::ops::Range<f64> = 100.0..200.0;
const STATUS_RANGE: std::ops::RangeInclusive<f64> = 100.0..=599.0;
/// The pseudo-headers the compatibility API refuses to set.
const PSEUDO_HEADERS: [&str; 5] = [
    headers::STATUS,
    headers::METHOD,
    headers::PATH,
    headers::AUTHORITY,
    headers::SCHEME,
];
const CONNECTION: &str = "connection";
const TRAILERS: &str = "trailers";
const EXPECT_CONTINUE: &str = "100-continue";
const STATUS_MESSAGE_WARNING: &str = "Status message is not supported by HTTP/2 (RFC7540 8.1.2.4)";
const CONNECTION_HEADER_WARNING: &str = "The provided connection header is not valid, the value will be dropped from the header and will never be in use.";
const UNSUPPORTED_WARNING: &str = "UnsupportedWarning";

members!(
    Member,
    "http2Compat",
    Route,
    {
        RequestSlots(RequestSlots) [
            RequestAborted,
            RequestHeaders,
            RequestRawHeaders,
            RequestTrailers,
            RequestRawTrailers,
            RequestStream,
            ResponseStream,
            RequestComplete,
            RequestSocket,
        ],
        RequestMessage(RequestMessage) [
            Method,
            SetMethod,
            Authority,
            Scheme,
            Url,
            SetUrl,
            HttpVersionMajor,
            HttpVersionMinor,
            HttpVersion,
        ],
        RequestLifecycle(RequestLifecycle) [
            RequestConstruct,
            RequestRead,
            RequestSetTimeout,
            RequestPause,
            RequestResume,
        ],
        ResponseState(ResponseState) [
            ResponseConstruct,
            Header,
            HeadersSent,
            WritableEnded,
            ResponseSocket,
            SendDate,
            SetSendDate,
            StatusCode,
            SetStatusCode,
            WritableCorked,
            WritableHighWaterMark,
            WritableFinished,
            WritableLength,
            WritableObjectMode,
            WritableNeedDrain,
        ],
        HeaderAccess(HeaderAccess) [
            StatusMessage,
            SetStatusMessage,
            SetTrailer,
            AddTrailers,
            GetHeader,
            GetHeaderNames,
            GetHeaders,
        ],
        HeaderChanges(HeaderChanges) [
            HasHeader,
            RemoveHeader,
            SetHeader,
            AppendHeader,
            FlushHeaders,
        ],
        ResponseWrites(ResponseWrites) [
            WriteHead,
            Write,
            End,
            WriteContinue,
            WriteInformation,
            WriteEarlyHints,
            Cork,
            Uncork,
            Destroy,
            ResponseSetTimeout,
            CreatePushResponse,
        ],
        RequestListeners(RequestListeners) [
            /// The stream listeners of a request and of a response.
            StreamData,
            StreamTrailers,
            StreamEnd,
            StreamError,
            StreamAbortedRequest,
            StreamCloseRequest,
            StreamTimeout,
        ],
        ResponseListeners(ResponseListeners) [
            StreamDrain,
            StreamCloseResponse,
            StreamTrailersReady,
            ResumeStream,
            /// `createPushResponse`'s `pushStream` callback.
            PushResponse,
        ],
        Socket(Socket) [
            /// The traps of `req.socket` and `res.socket`.
            SocketHas,
            SocketGet,
            SocketSet,
            SocketPrototype,
        ],
    }
);

/// `Http2ServerRequest.prototype`'s accessors: name, getter and setter.
const REQUEST_ACCESSORS: &[(&str, Member, Option<Member>)] = &[
    ("aborted", Member::RequestAborted, None),
    ("complete", Member::RequestComplete, None),
    ("stream", Member::RequestStream, None),
    ("headers", Member::RequestHeaders, None),
    ("rawHeaders", Member::RequestRawHeaders, None),
    ("trailers", Member::RequestTrailers, None),
    ("rawTrailers", Member::RequestRawTrailers, None),
    ("httpVersionMajor", Member::HttpVersionMajor, None),
    ("httpVersionMinor", Member::HttpVersionMinor, None),
    ("httpVersion", Member::HttpVersion, None),
    ("socket", Member::RequestSocket, None),
    ("connection", Member::RequestSocket, None),
    ("method", Member::Method, Some(Member::SetMethod)),
    ("authority", Member::Authority, None),
    ("scheme", Member::Scheme, None),
    ("url", Member::Url, Some(Member::SetUrl)),
];

/// `Http2ServerRequest.prototype`'s methods.
const REQUEST_METHODS: &[(&str, Member)] = &[
    ("_read", Member::RequestRead),
    ("setTimeout", Member::RequestSetTimeout),
];

/// `Http2ServerResponse.prototype`'s accessors: name, getter and setter.
const RESPONSE_ACCESSORS: &[(&str, Member, Option<Member>)] = &[
    ("_header", Member::Header, None),
    ("writableEnded", Member::WritableEnded, None),
    ("finished", Member::WritableEnded, None),
    ("socket", Member::ResponseSocket, None),
    ("connection", Member::ResponseSocket, None),
    ("stream", Member::ResponseStream, None),
    ("headersSent", Member::HeadersSent, None),
    ("sendDate", Member::SendDate, Some(Member::SetSendDate)),
    (
        "statusCode",
        Member::StatusCode,
        Some(Member::SetStatusCode),
    ),
    ("writableCorked", Member::WritableCorked, None),
    ("writableHighWaterMark", Member::WritableHighWaterMark, None),
    ("writableFinished", Member::WritableFinished, None),
    ("writableLength", Member::WritableLength, None),
    ("writableObjectMode", Member::WritableObjectMode, None),
    ("writableNeedDrain", Member::WritableNeedDrain, None),
    (
        "statusMessage",
        Member::StatusMessage,
        Some(Member::SetStatusMessage),
    ),
];

/// `Http2ServerResponse.prototype`'s methods.
const RESPONSE_METHODS: &[(&str, Member)] = &[
    ("setTrailer", Member::SetTrailer),
    ("addTrailers", Member::AddTrailers),
    ("getHeader", Member::GetHeader),
    ("getHeaderNames", Member::GetHeaderNames),
    ("getHeaders", Member::GetHeaders),
    ("hasHeader", Member::HasHeader),
    ("removeHeader", Member::RemoveHeader),
    ("setHeader", Member::SetHeader),
    ("appendHeader", Member::AppendHeader),
    ("flushHeaders", Member::FlushHeaders),
    ("writeHead", Member::WriteHead),
    ("cork", Member::Cork),
    ("uncork", Member::Uncork),
    ("write", Member::Write),
    ("end", Member::End),
    ("destroy", Member::Destroy),
    ("setTimeout", Member::ResponseSetTimeout),
    ("createPushResponse", Member::CreatePushResponse),
    ("writeInformation", Member::WriteInformation),
    ("writeContinue", Member::WriteContinue),
    ("writeEarlyHints", Member::WriteEarlyHints),
];

/// The traps of `req.socket` and `res.socket`.
const SOCKET_TRAPS: &[(&str, Member)] = &[
    ("has", Member::SocketHas),
    ("get", Member::SocketGet),
    ("set", Member::SocketSet),
    ("getPrototypeOf", Member::SocketPrototype),
];

pub(super) fn build(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let stream_module = crate::modules::stream_shared_vm::module(c)?;
    let request = request_class(c, stream_module)?;
    let response = response_class(c, stream_module)?;
    let handler = proxy_handler(c, SOCKET_TRAPS)?;
    set_class(c, Class::StreamSocketHandler, handler)?;
    Ok((request, response))
}

/// `Http2ServerRequest`: a Readable whose prototype carries the request's accessors.
fn request_class(c: &mut Context<'_>, stream_module: RootId) -> Result<RootId, RootedError> {
    let readable = get(c, stream_module, "Readable")?;
    let request = constructor(c, Member::RequestConstruct, "Http2ServerRequest")?;
    crate::modules::stream_shared_vm::inherit(c, request, readable)?;
    let prototype = get(c, request, "prototype")?;
    accessors(c, prototype, REQUEST_ACCESSORS)?;
    class_methods(c, prototype, REQUEST_METHODS)?;
    set_class(c, Class::Http2ServerRequest, request)?;
    Ok(request)
}

/// `Http2ServerResponse`: a Stream whose prototype carries the response's accessors and methods.
fn response_class(c: &mut Context<'_>, stream_module: RootId) -> Result<RootId, RootedError> {
    let base = get(c, stream_module, "Stream")?;
    let response = constructor(c, Member::ResponseConstruct, "Http2ServerResponse")?;
    crate::modules::stream_shared_vm::inherit(c, response, base)?;
    let prototype = get(c, response, "prototype")?;
    accessors(c, prototype, RESPONSE_ACCESSORS)?;
    class_methods(c, prototype, RESPONSE_METHODS)?;
    set_class(c, Class::Http2ServerResponse, response)?;
    Ok(response)
}

fn state(c: &mut Context<'_>, object: RootId) -> Outcome {
    get_slot(c, object, Slot::CompatState)
}

fn state_flag(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let state = state(c, object)?;
    truthy_member(c, state, name)
}

fn set_state(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let state = state(c, object)?;
    put(c, state, name, value)
}

fn stream(c: &mut Context<'_>, object: RootId) -> Outcome {
    get_slot(c, object, Slot::Stream)
}

/// `res.cork()`, `req.pause()` and the like: the same method on the stream, answered `undefined`.
fn call_stream_method(c: &mut Context<'_>, object: RootId, name: &str) -> Outcome {
    let stream = stream(c, object)?;
    call_method(c, stream, name, &[])?;
    Ok(c.undefined())
}

/// A method's result when it returns `undefined` once its effect succeeded.
fn undefined_on_ok(result: Result<(), RootedError>, undefined: RootId) -> Outcome {
    result.map(|()| undefined)
}

/// `stream.setTimeout(msecs, callback)` on a request or response that is still open.
fn set_stream_timeout(
    c: &mut Context<'_>,
    this: RootId,
    msecs: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if state_flag(c, this, "closed")? {
        return Ok(());
    }
    let stream = stream(c, this)?;
    call_method(c, stream, "setTimeout", &[msecs, callback])?;
    Ok(())
}

/// `req.socket` and `res.socket`: a `Proxy` of the stream, reaching its session's socket
/// for what the stream does not answer itself (compat.js's `proxySocketHandler`).
fn socket_of(c: &mut Context<'_>, stream: RootId) -> Outcome {
    cached_socket_proxy(c, stream, Class::StreamSocketHandler)
}

/// What the proxy reaches for the members the stream does not own: the session's socket
/// while the stream has a session, else the stream.
fn socket_target(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let session = get(c, stream, "session")?;
    if !c.is_object_rooted(session)? {
        return Ok(stream);
    }
    get_slot(c, session, Slot::Socket)
}

/// A process-wide one-time warning (`statusMessageWarned`, `statusConnectionHeaderWarned`).
fn warn_once(
    c: &mut Context<'_>,
    message: &str,
    select: fn(&mut super::State) -> &mut bool,
) -> Result<(), RootedError> {
    let first = with_state(c, |state| !std::mem::replace(select(state), true));
    if first {
        emit_warning(c, message, Some(UNSUPPORTED_WARNING))?;
    }
    Ok(())
}

/// `onServerStream(ServerRequest, ServerResponse, stream, headers, flags, rawHeaders)`.
pub(super) fn on_server_stream(
    c: &mut Context<'_>,
    server: RootId,
    request_class: RootId,
    response_class: RootId,
    stream: RootId,
    headers: RootId,
    raw: RootId,
) -> Result<(), RootedError> {
    let undefined = c.undefined();
    let request = c.construct_rooted(
        request_class,
        request_class,
        &[stream, headers, undefined, raw],
    )?;
    let response = c.construct_rooted(response_class, response_class, &[stream])?;
    let method = get(c, headers, headers::METHOD)?;
    if c.string_text(method)?.as_deref() == Some("CONNECT") {
        return connect_request(c, server, request, response);
    }
    let expect = get(c, headers, "expect")?;
    if !is_undefined(c, expect) {
        return expect_request(c, server, request, response, expect);
    }
    emit(c, server, "request", &[request, response]).map(drop)
}

/// A `CONNECT` request nobody listens for is refused with 405.
fn connect_request(
    c: &mut Context<'_>,
    server: RootId,
    request: RootId,
    response: RootId,
) -> Result<(), RootedError> {
    if !emit(c, server, "connect", &[request, response])? {
        put_number(c, response, "statusCode", STATUS_METHOD_NOT_ALLOWED)?;
        call_method(c, response, "end", &[])?;
    }
    Ok(())
}

/// A request with an `Expect` header: `100-continue` goes to `checkContinue` or is answered
/// with a continue and then delivered; any other expectation goes to `checkExpectation`.
fn expect_request(
    c: &mut Context<'_>,
    server: RootId,
    request: RootId,
    response: RootId,
    expect: RootId,
) -> Result<(), RootedError> {
    if c.string_text(expect)?.as_deref() == Some(EXPECT_CONTINUE) {
        if crate::modules::stream_shared_vm::listener_count(c, server, "checkContinue")? > 0.0 {
            emit(c, server, "checkContinue", &[request, response])?;
        } else {
            call_method(c, response, "writeContinue", &[])?;
            emit(c, server, "request", &[request, response])?;
        }
    } else if crate::modules::stream_shared_vm::listener_count(c, server, "checkExpectation")? > 0.0
    {
        emit(c, server, "checkExpectation", &[request, response])?;
    } else {
        put_number(c, response, "statusCode", STATUS_EXPECTATION_FAILED)?;
        call_method(c, response, "end", &[])?;
    }
    Ok(())
}
