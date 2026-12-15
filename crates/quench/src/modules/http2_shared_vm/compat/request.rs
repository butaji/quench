//! The request side of the compatibility API: `Http2ServerRequest`'s slots, message fields
//! and lifecycle, and its construction over the stream.

use super::*;
use crate::modules::http2_shared_vm::{assign, closure, slot_truthy};
use crate::modules::stream_shared_vm::{next_tick, on, put_bool, truthy_member};
use crate::modules::util_shared_vm::validate_string;

/// The request members that read the request's slots or its stream.
pub(super) fn request_slots(c: &mut Context<'_>, this: RootId, member: RequestSlots) -> Outcome {
    match member {
        RequestSlots::RequestAborted => get_slot(c, this, Slot::Aborted),
        RequestSlots::RequestHeaders => get_slot(c, this, Slot::Headers),
        RequestSlots::RequestRawHeaders => get_slot(c, this, Slot::RawHeaders),
        RequestSlots::RequestTrailers => get_slot(c, this, Slot::Trailers),
        RequestSlots::RequestRawTrailers => get_slot(c, this, Slot::RawTrailers),
        RequestSlots::RequestStream | RequestSlots::ResponseStream => stream(c, this),
        RequestSlots::RequestSocket => {
            let stream = stream(c, this)?;
            socket_of(c, stream)
        }
        RequestSlots::RequestComplete => request_complete(c, this),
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
    member: RequestMessage,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        RequestMessage::Method => request_header(c, this, headers::METHOD),
        RequestMessage::SetMethod => undefined_on_ok(set_method(c, this, at(0)), undefined),
        RequestMessage::Authority => {
            let headers = get_slot(c, this, Slot::Headers)?;
            headers::authority(c, headers)
        }
        RequestMessage::Scheme => request_header(c, this, headers::SCHEME),
        RequestMessage::Url => request_header(c, this, headers::PATH),
        RequestMessage::SetUrl => undefined_on_ok(set_url(c, this, at(0)), undefined),
        RequestMessage::HttpVersionMajor => Ok(c.number(HTTP_VERSION_MAJOR)),
        RequestMessage::HttpVersionMinor => Ok(c.number(HTTP_VERSION_MINOR)),
        RequestMessage::HttpVersion => Ok(c.string_rooted(HTTP_VERSION)),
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
    member: RequestLifecycle,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        RequestLifecycle::RequestConstruct => {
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
        RequestLifecycle::RequestRead => request_read(c, this, undefined),
        RequestLifecycle::RequestSetTimeout => {
            set_stream_timeout(c, this, at(0), at(1))?;
            Ok(this)
        }
        RequestLifecycle::RequestPause => call_stream_method(c, this, "pause"),
        RequestLifecycle::RequestResume => call_stream_method(c, this, "resume"),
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
