//! `IncomingMessage` (lib/_http_incoming.js): a `Readable` of a message's body that the
//! parser pushes into, with the head's fields and its headers folded lazily from
//! `rawHeaders`.

#[path = "incoming/fields.rs"]
mod fields;

pub(crate) use self::fields::add_header_lines;
use self::fields::{add_header_line, add_header_line_distinct, folded, set_folded, Fold};

use super::{captured, current, function, get_slot, put_slot, Slot};
use crate::modules::host_members::leading;
use crate::modules::js::{
    arg, call_method, get, is_nullish, is_string, is_undefined, put, Context, Outcome,
};
use crate::modules::stream_shared_vm::{
    emit, listener_count, next_tick, number, put_bool, truthy_member,
};
use quench_runtime::{RootId, RootedError};

/// The arguments an `_addHeaderLine` call takes: `field`, `value` and the destination.
const HEADER_LINE_ARGUMENTS: usize = 3;

crate::modules::host_members::members!(
    Member,
    "httpIncoming",
    [
        Construct,
        Connection,
        SetConnection,
        Headers,
        SetHeaders,
        HeadersDistinct,
        SetHeadersDistinct,
        Trailers,
        SetTrailers,
        TrailersDistinct,
        SetTrailersDistinct,
        SetTimeout,
        Read,
        Destroy,
        AddHeaderLines,
        AddHeaderLine,
        AddHeaderLineDistinct,
        Dump,
        /// `_destroy`'s wait for the socket it destroyed to finish.
        SocketFinished,
        /// `onError(self, error, cb)` on the next tick.
        DestroyDone,
    ]
);

pub(crate) fn build(c: &mut Context<'_>) -> Outcome {
    let stream_module = crate::modules::stream_shared_vm::module(c)?;
    let readable = get(c, stream_module, "Readable")?;
    let class = super::constructor(c, Member::Construct, "IncomingMessage")?;
    crate::modules::stream_shared_vm::inherit(c, class, readable)?;
    let prototype = get(c, class, "prototype")?;
    define_accessors(c, prototype)?;
    super::methods(
        c,
        prototype,
        &[
            ("setTimeout", Member::SetTimeout),
            ("_read", Member::Read),
            ("_destroy", Member::Destroy),
            ("_addHeaderLines", Member::AddHeaderLines),
            ("_addHeaderLine", Member::AddHeaderLine),
            ("_addHeaderLineDistinct", Member::AddHeaderLineDistinct),
            ("_dump", Member::Dump),
        ],
    )?;
    Ok(class)
}

/// The head's accessor properties: each getter with its setter.
fn define_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    super::accessors(
        c,
        prototype,
        &[
            (
                "connection",
                Member::Connection,
                Some(Member::SetConnection),
            ),
            ("headers", Member::Headers, Some(Member::SetHeaders)),
            (
                "headersDistinct",
                Member::HeadersDistinct,
                Some(Member::SetHeadersDistinct),
            ),
            ("trailers", Member::Trailers, Some(Member::SetTrailers)),
            (
                "trailersDistinct",
                Member::TrailersDistinct,
                Some(Member::SetTrailersDistinct),
            ),
        ],
    )
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let which = current::<Member>(c)?;
    head_member(c, this, args, which)
}

/// The construction, the connection and the reading and destruction of a message.
fn head_member(c: &mut Context<'_>, this: RootId, args: &[RootId], which: Member) -> Outcome {
    match which {
        Member::Construct => {
            let socket = arg(c, args, 0);
            initialize(c, this, socket).map(|_| c.undefined())
        }
        Member::Connection => get(c, this, "socket"),
        Member::SetConnection => {
            let value = arg(c, args, 0);
            put(c, this, "socket", value).map(|_| c.undefined())
        }
        Member::SetTimeout => {
            let (msecs, callback) = (arg(c, args, 0), arg(c, args, 1));
            set_timeout(c, this, msecs, callback)
        }
        Member::Read => read(c, this).map(|_| c.undefined()),
        Member::Dump => dump(c, this).map(|_| c.undefined()),
        Member::Destroy => {
            let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
            destroy(c, this, error, callback).map(|_| c.undefined())
        }
        Member::Headers
        | Member::SetHeaders
        | Member::HeadersDistinct
        | Member::SetHeadersDistinct
        | Member::Trailers
        | Member::SetTrailers
        | Member::TrailersDistinct
        | Member::SetTrailersDistinct
        | Member::AddHeaderLines
        | Member::AddHeaderLine
        | Member::AddHeaderLineDistinct
        | Member::SocketFinished
        | Member::DestroyDone => field_member(c, this, args, which),
    }
}

/// The head's folded headers and trailers, read and written.
fn field_member(c: &mut Context<'_>, this: RootId, args: &[RootId], which: Member) -> Outcome {
    match which {
        Member::Headers => folded(c, this, Fold::Headers),
        Member::HeadersDistinct => folded(c, this, Fold::HeadersDistinct),
        Member::Trailers => folded(c, this, Fold::Trailers),
        Member::TrailersDistinct => folded(c, this, Fold::TrailersDistinct),
        Member::SetHeaders => set_folded(c, this, Fold::Headers, args),
        Member::SetHeadersDistinct => set_folded(c, this, Fold::HeadersDistinct, args),
        Member::SetTrailers => set_folded(c, this, Fold::Trailers, args),
        Member::SetTrailersDistinct => set_folded(c, this, Fold::TrailersDistinct, args),
        Member::Construct
        | Member::Connection
        | Member::SetConnection
        | Member::SetTimeout
        | Member::Read
        | Member::Destroy
        | Member::AddHeaderLines
        | Member::AddHeaderLine
        | Member::AddHeaderLineDistinct
        | Member::Dump
        | Member::SocketFinished
        | Member::DestroyDone => header_member(c, this, args, which),
    }
}

/// The raw header lines, and the destruction that waits on the socket.
fn header_member(c: &mut Context<'_>, this: RootId, args: &[RootId], which: Member) -> Outcome {
    match which {
        Member::AddHeaderLines => {
            let (headers, count) = (arg(c, args, 0), arg(c, args, 1));
            add_header_lines(c, this, headers, count).map(|_| c.undefined())
        }
        Member::AddHeaderLine => {
            let ([field, value, destination], _) = leading::<HEADER_LINE_ARGUMENTS>(c, args);
            add_header_line(c, this, field, value, destination).map(|_| c.undefined())
        }
        Member::AddHeaderLineDistinct => {
            let ([field, value, destination], _) = leading::<HEADER_LINE_ARGUMENTS>(c, args);
            add_header_line_distinct(c, field, value, destination).map(|_| c.undefined())
        }
        Member::SocketFinished => socket_finished(c, args).map(|_| c.undefined()),
        Member::DestroyDone => destroy_done(c).map(|_| c.undefined()),
        Member::Construct
        | Member::Connection
        | Member::SetConnection
        | Member::Headers
        | Member::SetHeaders
        | Member::HeadersDistinct
        | Member::SetHeadersDistinct
        | Member::Trailers
        | Member::SetTrailers
        | Member::TrailersDistinct
        | Member::SetTrailersDistinct
        | Member::SetTimeout
        | Member::Read
        | Member::Destroy
        | Member::Dump => unreachable!("not an incoming member"),
    }
}

/// `setTimeout(msecs, callback)`: the socket's timeout, and `callback` on `timeout`.
fn set_timeout(c: &mut Context<'_>, this: RootId, msecs: RootId, callback: RootId) -> Outcome {
    if c.truthy_rooted(callback)? {
        crate::modules::stream_shared_vm::on(c, this, "timeout", callback)?;
    }
    let socket = get(c, this, "socket")?;
    call_method(c, socket, "setTimeout", &[msecs])?;
    Ok(this)
}

/// `_read`: a socket the parser paused flows again, once the message is consumed.
fn read(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    if !truthy_member(c, this, "_consuming")? {
        let state = get(c, this, "_readableState")?;
        put_bool(c, state, "readingMore", false)?;
        put_bool(c, this, "_consuming", true)?;
    }
    let socket = get(c, this, "socket")?;
    if !is_nullish(c, socket) && truthy_member(c, socket, "readable")? {
        read_start(c, socket)?;
    }
    Ok(())
}

/// `_destroy`'s wait for the socket it destroyed: its cleanup runs, then `onError` on the next
/// tick.
fn socket_finished(c: &mut Context<'_>, args: &[RootId]) -> Result<(), RootedError> {
    let [message, error, callback, cleanup] = captured(c)?;
    let mut failure = arg(c, args, 0);
    if crate::modules::stream_shared_vm::errors::has_code(
        c,
        failure,
        crate::modules::codes::STREAM_PREMATURE_CLOSE.as_str(),
    )? {
        failure = c.null();
    }
    let cleanup = get(c, cleanup, "0")?;
    let undefined = c.undefined();
    c.call_rooted(cleanup, undefined, &[])?;
    let error = if c.truthy_rooted(failure)? {
        failure
    } else {
        error
    };
    let done = function(
        c,
        Member::DestroyDone,
        "onError",
        &[message, error, callback],
    )?;
    next_tick(c, done, &[]).map(drop)
}

/// `onError(self, error, cb)` on the next tick: the callback, given the error when there is a
/// listener for it.
fn destroy_done(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [message, error, callback] = captured(c)?;
    let undefined = c.undefined();
    if listener_count(c, message, "error")? == 0.0 {
        c.call_rooted(callback, undefined, &[])?;
    } else {
        c.call_rooted(callback, undefined, &[error])?;
    }
    Ok(())
}

/// The stream options a message's socket gives: its high-water mark, when it has a socket.
fn stream_options(c: &mut Context<'_>, socket: RootId) -> Outcome {
    if !c.truthy_rooted(socket)? {
        return Ok(c.undefined());
    }
    let options = c.object_rooted()?;
    let mark = get(c, socket, "readableHighWaterMark")?;
    put(c, options, "highWaterMark", mark)?;
    Ok(options)
}

/// `IncomingMessage.call(this, socket)`: the fields Node's constructor assigns, in order.
pub(crate) fn initialize(
    c: &mut Context<'_>,
    this: RootId,
    socket: RootId,
) -> Result<(), RootedError> {
    let stream_module = crate::modules::stream_shared_vm::module(c)?;
    let readable = get(c, stream_module, "Readable")?;
    let options = stream_options(c, socket)?;
    c.call_rooted(readable, this, &[options])?;
    let state = get(c, this, "_readableState")?;
    put_bool(c, state, "readingMore", true)?;
    put(c, this, "socket", socket)?;
    let null = c.null();
    for name in ["httpVersionMajor", "httpVersionMinor", "httpVersion"] {
        put(c, this, name, null)?;
    }
    put_bool(c, this, "complete", false)?;
    let zero = c.number(0.0);
    put_slot(c, this, Slot::Headers, null)?;
    put_slot(c, this, Slot::HeadersCount, zero)?;
    let raw = c.array_rooted(&[])?;
    put(c, this, "rawHeaders", raw)?;
    put_slot(c, this, Slot::Trailers, null)?;
    put_slot(c, this, Slot::TrailersCount, zero)?;
    let raw = c.array_rooted(&[])?;
    put(c, this, "rawTrailers", raw)?;
    put_bool(c, this, "joinDuplicateHeaders", false)?;
    put_bool(c, this, "aborted", false)?;
    put(c, this, "upgrade", null)?;
    let empty = c.string_rooted("");
    put(c, this, "url", empty)?;
    put(c, this, "method", null)?;
    put(c, this, "statusCode", null)?;
    put(c, this, "statusMessage", null)?;
    put(c, this, "client", socket)?;
    put_bool(c, this, "_consuming", false)?;
    put_bool(c, this, "_dumped", false)
}

/// `readStart(socket)`: let a socket the parser paused flow again.
pub(crate) fn read_start(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    if !is_nullish(c, socket)
        && !truthy_member(c, socket, "_paused")?
        && truthy_member(c, socket, "readable")?
    {
        call_method(c, socket, "resume", &[])?;
    }
    Ok(())
}

pub(crate) fn dump(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    if truthy_member(c, this, "_dumped")? {
        return Ok(());
    }
    put_bool(c, this, "_dumped", true)?;
    let data = c.string_rooted("data");
    call_method(c, this, "removeAllListeners", &[data])?;
    call_method(c, this, "resume", &[]).map(drop)
}

fn destroy(
    c: &mut Context<'_>,
    this: RootId,
    error: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if !truthy_member(c, this, "readableEnded")? || !truthy_member(c, this, "complete")? {
        put_bool(c, this, "aborted", true)?;
        emit(c, this, "aborted", &[])?;
    }
    let socket = get(c, this, "socket")?;
    if !is_nullish(c, socket)
        && !truthy_member(c, socket, "destroyed")?
        && truthy_member(c, this, "aborted")?
    {
        call_method(c, socket, "destroy", &[error])?;
        let cell = c.array_rooted(&[])?;
        let finished = function(
            c,
            Member::SocketFinished,
            "",
            &[this, error, callback, cell],
        )?;
        let undefined = c.undefined();
        let cleanup = crate::modules::stream_shared_vm::eos::eos(c, socket, undefined, finished)?;
        put(c, cell, "0", cleanup)
    } else {
        let done = function(c, Member::DestroyDone, "onError", &[this, error, callback])?;
        next_tick(c, done, &[])
    }
}
