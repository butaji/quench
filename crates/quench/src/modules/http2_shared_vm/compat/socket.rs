//! The socket traps of `req.socket` and `res.socket`: a proxy reaches the stream's own members
//! first and the session's socket for the rest, and refuses the calls that manipulate the socket.

use super::*;
use crate::modules::http2_shared_vm::faults::Fault;
use crate::modules::http2_shared_vm::{bound, throw};

/// The socket members the stream answers itself, bound to it.
const STREAM_BOUND: [&str; 5] = ["on", "once", "end", "emit", "destroy"];
/// The socket members read from and written to the stream as they are.
const STREAM_FIELDS: [&str; 2] = ["writable", "destroyed"];
/// The socket members the compatibility socket refuses.
const SOCKET_MANIPULATION: [&str; 4] = ["write", "read", "pause", "resume"];

/// The socket traps of the current call: `has`, `get`, `set` and `getPrototypeOf`.
pub(super) fn socket_traps(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::SocketHas => socket_has(c, at(0), at(1)),
        Member::SocketGet => socket_get(c, at(0), at(1)),
        Member::SocketSet => socket_set(c, at(0), at(1), at(THIRD_ARGUMENT)),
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
        | Member::ResumeStream
        | Member::StreamDrain
        | Member::StreamCloseResponse
        | Member::StreamTrailersReady
        | Member::PushResponse
        | Member::SocketPrototype => {
            let target = socket_target(c, at(0))?;
            c.prototype_rooted(target)
        }
    }
}

/// `'property' in socket`: the stream has it, or the socket's target does.
fn socket_has(c: &mut Context<'_>, stream: RootId, property: RootId) -> Outcome {
    let target = socket_target(c, stream)?;
    let has =
        c.has_property_rooted(stream, property)? || c.has_property_rooted(target, property)?;
    Ok(c.boolean(has))
}

/// `socket[property]`.
fn socket_get(c: &mut Context<'_>, stream: RootId, property: RootId) -> Outcome {
    let name = c.string_text(property)?;
    match name.as_deref() {
        Some(name) if STREAM_BOUND.contains(&name) => {
            let value = get(c, stream, name)?;
            bound(c, value, stream)
        }
        Some(name) if STREAM_FIELDS.contains(&name) => get(c, stream, name),
        Some("readable") => socket_readable(c, stream),
        Some("setTimeout") => {
            let owner = timeout_owner(c, stream)?;
            let value = get(c, owner, "setTimeout")?;
            bound(c, value, owner)
        }
        Some(name) if SOCKET_MANIPULATION.contains(&name) => {
            Err(throw(c, Fault::NoSocketManipulation, &[]))
        }
        _ => {
            let target = socket_target(c, stream)?;
            let value = c.get_property_rooted(target, property)?;
            bound(c, value, target)
        }
    }
}

/// `socket.readable`: the request's readable side, or the stream's once destroyed or without
/// a request.
fn socket_readable(c: &mut Context<'_>, stream: RootId) -> Outcome {
    if truthy_member(c, stream, "destroyed")? {
        return Ok(c.boolean(false));
    }
    let request = get_slot(c, stream, Slot::Request)?;
    let source = object_or(c, request, stream)?;
    get(c, source, "readable")
}

/// `socket[property] = value`.
fn socket_set(c: &mut Context<'_>, stream: RootId, property: RootId, value: RootId) -> Outcome {
    let name = c.string_text(property)?;
    match name.as_deref() {
        Some(name)
            if STREAM_BOUND.contains(&name)
                || STREAM_FIELDS.contains(&name)
                || name == "readable" =>
        {
            put(c, stream, name, value)?;
        }
        Some("setTimeout") => {
            let owner = timeout_owner(c, stream)?;
            put(c, owner, "setTimeout", value)?;
        }
        Some(name) if SOCKET_MANIPULATION.contains(&name) => {
            return Err(throw(c, Fault::NoSocketManipulation, &[]));
        }
        _ => {
            let target = socket_target(c, stream)?;
            c.set_property_rooted(target, property, value, target)?;
        }
    }
    Ok(c.boolean(true))
}

/// The object that answers `setTimeout` for the stream: its session, else the stream.
fn timeout_owner(c: &mut Context<'_>, stream: RootId) -> Result<RootId, RootedError> {
    let session = get(c, stream, "session")?;
    object_or(c, session, stream)
}

/// `value` when it is an object, else `fallback`.
fn object_or(c: &mut Context<'_>, value: RootId, fallback: RootId) -> Result<RootId, RootedError> {
    if c.is_object_rooted(value)? {
        Ok(value)
    } else {
        Ok(fallback)
    }
}
