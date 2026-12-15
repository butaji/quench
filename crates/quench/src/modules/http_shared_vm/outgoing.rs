//! `OutgoingMessage` (lib/_http_outgoing.js): a legacy `Stream` that renders a message head
//! from its headers and writes it, with the body's framing, to the socket assigned to it,
//! buffering what it is given before one is.

#[path = "outgoing/callbacks.rs"]
mod callbacks;
#[path = "outgoing/end.rs"]
mod end;
#[path = "outgoing/flush.rs"]
mod flush;
#[path = "outgoing/headers.rs"]
mod headers;
#[path = "outgoing/init.rs"]
mod init;
#[path = "outgoing/store_header.rs"]
mod store_header;
#[path = "outgoing/writable.rs"]
mod writable;
#[path = "outgoing/write.rs"]
mod write;

pub(crate) use flush::flush;
pub(crate) use headers::{
    has_invalid_header_char, is_token, set_header, validate_header_name, validate_header_value,
};
pub(crate) use init::initialize;
pub(crate) use store_header::{has_token, store_header};

use super::{
    byte_length, captured, current, format, function, get_slot, put_slot, throw_coded, ErrorClass,
    Slot,
};
use crate::modules::js::{
    arg, call_method, get, is_null, is_nullish, is_string, is_undefined, put, Context, Outcome,
};
use crate::modules::stream_shared_vm::{
    emit, next_tick, number, once, put_bool, put_number, truthy_member,
};
use headers::header_member;
use quench_runtime::{RootId, RootedError};
use writable::writable_member;
use write::write_member;

/// Node's `getDefaultHighWaterMark()` for byte streams.
pub(crate) const DEFAULT_HIGH_WATER_MARK: f64 = 64.0 * 1024.0;
/// The radix of a chunk-size line.
pub(crate) const CHUNK_SIZE_RADIX: u32 = 16;

crate::modules::host_members::members!(
    Member,
    "httpOutgoing",
    [
        Construct,
        Errored,
        Closed,
        WritableFinished,
        WritableObjectMode,
        WritableLength,
        WritableHighWaterMark,
        WritableCorked,
        Connection,
        SetConnection,
        RenderHeaders,
        Cork,
        Uncork,
        SetTimeout,
        Destroy,
        Send,
        WriteRaw,
        StoreHeader,
        SetHeader,
        SetHeaders,
        AppendHeader,
        GetHeader,
        GetHeaderNames,
        GetRawHeaderNames,
        GetHeaders,
        HasHeader,
        RemoveHeader,
        ImplicitHeader,
        HeadersSent,
        WritableEnded,
        WritableNeedDrain,
        Write,
        AddTrailers,
        End,
        Finish,
        Flush,
        FlushOutput,
        FlushHeaders,
        Pipe,
        /// `onFinish.bind(undefined, msg)`.
        OnFinish,
        /// `emitErrorNt(msg, err, callback)`.
        EmitError,
        /// `connectionCorkNT(socket)`.
        UncorkSocket,
        /// `socket.setTimeout(msecs)` once a socket is assigned.
        SocketSetTimeout,
        /// `socket.destroy(error)` once a socket is assigned.
        SocketDestroy,
    ]
);

pub(crate) fn build(c: &mut Context<'_>) -> Outcome {
    let stream_module = crate::modules::stream_shared_vm::module(c)?;
    let stream = get(c, stream_module, "Stream")?;
    let class = super::constructor(c, Member::Construct, "OutgoingMessage")?;
    crate::modules::stream_shared_vm::inherit(c, class, stream)?;
    let prototype = get(c, class, "prototype")?;
    state_accessors(c, prototype)?;
    lifecycle_methods(c, prototype)?;
    header_accessors(c, prototype)?;
    write_methods(c, prototype)?;
    Ok(class)
}

/// The connection and writable-state accessors.
fn state_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    super::accessors(
        c,
        prototype,
        &[
            ("errored", Member::Errored, None),
            ("closed", Member::Closed, None),
            ("writableFinished", Member::WritableFinished, None),
            ("writableObjectMode", Member::WritableObjectMode, None),
            ("writableLength", Member::WritableLength, None),
            ("writableHighWaterMark", Member::WritableHighWaterMark, None),
            ("writableCorked", Member::WritableCorked, None),
            (
                "connection",
                Member::Connection,
                Some(Member::SetConnection),
            ),
            ("socket", Member::Connection, Some(Member::SetConnection)),
        ],
    )
}

/// The socket hand-off, timeout and destroy methods, and the header renderers and setters.
fn lifecycle_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    super::methods(
        c,
        prototype,
        &[
            ("_renderHeaders", Member::RenderHeaders),
            ("cork", Member::Cork),
            ("uncork", Member::Uncork),
            ("setTimeout", Member::SetTimeout),
            ("destroy", Member::Destroy),
            ("_send", Member::Send),
            ("_writeRaw", Member::WriteRaw),
            ("_storeHeader", Member::StoreHeader),
            ("setHeader", Member::SetHeader),
            ("setHeaders", Member::SetHeaders),
            ("appendHeader", Member::AppendHeader),
            ("getHeader", Member::GetHeader),
            ("getHeaderNames", Member::GetHeaderNames),
            ("getRawHeaderNames", Member::GetRawHeaderNames),
            ("getHeaders", Member::GetHeaders),
            ("hasHeader", Member::HasHeader),
            ("removeHeader", Member::RemoveHeader),
            ("_implicitHeader", Member::ImplicitHeader),
        ],
    )
}

fn header_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    super::accessors(
        c,
        prototype,
        &[
            ("headersSent", Member::HeadersSent, None),
            ("writableEnded", Member::WritableEnded, None),
            ("writableNeedDrain", Member::WritableNeedDrain, None),
        ],
    )
}

fn write_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    super::methods(
        c,
        prototype,
        &[
            ("write", Member::Write),
            ("addTrailers", Member::AddTrailers),
            ("end", Member::End),
            ("_finish", Member::Finish),
            ("_flush", Member::Flush),
            ("_flushOutput", Member::FlushOutput),
            ("flushHeaders", Member::FlushHeaders),
            ("pipe", Member::Pipe),
        ],
    )
}

/// The members a message's own state answers, then the groups that own the rest of them.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member = current::<Member>(c)?;
    match member {
        Member::Construct => {
            let options = arg(c, args, 0);
            initialize(c, this, options)?;
            Ok(c.undefined())
        }
        Member::Errored => get_slot(c, this, Slot::Errored),
        Member::Closed => get(c, this, "_closed"),
        Member::Connection => socket(c, this),
        Member::SetConnection => {
            let value = arg(c, args, 0);
            set_connection(c, this, value)
        }
        Member::Cork => cork(c, this),
        Member::Uncork => {
            uncork(c, this)?;
            Ok(c.undefined())
        }
        Member::SetTimeout => set_timeout(c, this, args),
        Member::Destroy => {
            let error = arg(c, args, 0);
            destroy(c, this, error)
        }
        Member::WritableFinished
        | Member::WritableObjectMode
        | Member::WritableLength
        | Member::WritableHighWaterMark
        | Member::WritableCorked
        | Member::RenderHeaders
        | Member::Send
        | Member::WriteRaw
        | Member::StoreHeader
        | Member::SetHeader
        | Member::SetHeaders
        | Member::AppendHeader
        | Member::GetHeader
        | Member::GetHeaderNames
        | Member::GetRawHeaderNames
        | Member::GetHeaders
        | Member::HasHeader
        | Member::RemoveHeader
        | Member::ImplicitHeader
        | Member::HeadersSent
        | Member::WritableEnded
        | Member::WritableNeedDrain
        | Member::Write
        | Member::AddTrailers
        | Member::End
        | Member::Finish
        | Member::Flush
        | Member::FlushOutput
        | Member::FlushHeaders
        | Member::Pipe
        | Member::OnFinish
        | Member::EmitError
        | Member::UncorkSocket
        | Member::SocketSetTimeout
        | Member::SocketDestroy => writable_member(c, this, args, member),
    }
}

/// Assigning a socket moves the corks held here onto it, then stores it.
fn set_connection(c: &mut Context<'_>, this: RootId, value: RootId) -> Outcome {
    let previous = socket(c, this)?;
    for _ in 0..corked(c, this)? as usize {
        if !is_nullish(c, value) {
            call_method(c, value, "cork", &[])?;
        }
        if !is_nullish(c, previous) {
            call_method(c, previous, "uncork", &[])?;
        }
    }
    put_slot(c, this, Slot::Socket, value)?;
    Ok(c.undefined())
}

/// `cork()`: held on the socket once there is one, otherwise counted here.
fn cork(c: &mut Context<'_>, this: RootId) -> Outcome {
    let socket = socket(c, this)?;
    if is_nullish(c, socket) {
        let corked = corked(c, this)?;
        let value = c.number(corked + 1.0);
        put_slot(c, this, Slot::Corked, value)?;
    } else {
        call_method(c, socket, "cork", &[])?;
    }
    Ok(c.undefined())
}

pub(crate) fn socket(c: &mut Context<'_>, message: RootId) -> Outcome {
    get_slot(c, message, Slot::Socket)
}

fn corked(c: &mut Context<'_>, message: RootId) -> Result<f64, RootedError> {
    let corked = get_slot(c, message, Slot::Corked)?;
    c.to_number(corked)
}

fn uncork(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let socket = socket(c, this)?;
    if !is_nullish(c, socket) {
        call_method(c, socket, "uncork", &[])?;
    } else {
        let corked = corked(c, this)?;
        if corked > 0.0 {
            let value = c.number(corked - 1.0);
            put_slot(c, this, Slot::Corked, value)?;
        }
    }
    Ok(())
}

fn set_timeout(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (msecs, callback) = (arg(c, args, 0), arg(c, args, 1));
    if c.truthy_rooted(callback)? {
        crate::modules::stream_shared_vm::on(c, this, "timeout", callback)?;
    }
    let socket = socket(c, this)?;
    if is_nullish(c, socket) {
        let listener = function(
            c,
            Member::SocketSetTimeout,
            "socketSetTimeoutOnConnect",
            &[msecs],
        )?;
        once(c, this, "socket", listener)?;
    } else {
        call_method(c, socket, "setTimeout", &[msecs])?;
    }
    Ok(this)
}

pub(crate) fn destroy(c: &mut Context<'_>, this: RootId, error: RootId) -> Outcome {
    if truthy_member(c, this, "destroyed")? {
        return Ok(this);
    }
    put_bool(c, this, "destroyed", true)?;
    put_slot(c, this, Slot::Errored, error)?;
    let socket = socket(c, this)?;
    if is_nullish(c, socket) {
        let listener = function(c, Member::SocketDestroy, "socketDestroyOnConnect", &[error])?;
        once(c, this, "socket", listener)?;
    } else {
        call_method(c, socket, "destroy", &[error])?;
    }
    Ok(this)
}
