//! `WebSocket` (undici's `lib/web/websocket`): the RFC 6455 client over an `http`/`https`
//! upgrade, its frames, the close handshake and the `open`, `message`, `error` and `close`
//! events.

use crate::modules::host_members::{captured, current, members};
use crate::modules::js::{arg, call_method, get, is_nullish, is_undefined, put, Context, Outcome};
use crate::modules::keys::SLOT;
use crate::modules::message_event_shared_vm::{self as events, Event};
use crate::modules::webstreams_shared_vm::{self as web, literal, num, put_num};
use quench_runtime::{RootId, RootedError};
use std::mem::size_of;

#[path = "websocket_shared_vm/class_setup.rs"]
mod class_setup;
#[path = "websocket_shared_vm/constructor.rs"]
mod constructor;
#[path = "websocket_shared_vm/frames.rs"]
mod frames;
#[path = "websocket_shared_vm/handshake.rs"]
mod handshake;
#[path = "websocket_shared_vm/messages.rs"]
mod messages;

pub(crate) use class_setup::initialize_global;
use constructor::construct;
use frames::{
    close_payload, encode_frame, parse_frame, BINARY, CLOSE, CONTINUATION, PING, PONG, TEXT,
};
use handshake::on_upgrade;
use messages::{deliver, send_data};

members!(
    Member,
    "webSocket",
    [
        Construct,
        Close,
        Send,
        ReadyState,
        BufferedAmount,
        Url,
        Extensions,
        Protocol,
        GetHandler,
        SetHandler,
        GetBinaryType,
        SetBinaryType,
        OnUpgrade,
        OnResponse,
        OnRequestError,
        OnData,
        OnSocketClose,
        OnSocketError,
    ]
);

const INTERFACE: &str = "WebSocket";

/// The ready states, by value.
const CONNECTING: f64 = 0.0;
const OPEN: f64 = 1.0;
const CLOSING: f64 = 2.0;
const CLOSED: f64 = 3.0;

/// The event handler attributes, with the event each handles.
const HANDLERS: [(&str, &str); 4] = [
    ("onopen", "open"),
    ("onerror", "error"),
    ("onclose", "close"),
    ("onmessage", "message"),
];
const BINARY_TYPES: [&str; 2] = ["blob", "arraybuffer"];

/// The `upgrade` event's third argument: the bytes read past the response head.
const UPGRADE_HEAD_ARG: usize = 2;

/// Close codes: no status received, abnormal closure, invalid data, and the codes
/// `close()` accepts.
const NO_STATUS: f64 = 1005.0;
const ABNORMAL: f64 = 1006.0;
const NORMAL: u16 = 1000;
const APPLICATION_CODES: std::ops::RangeInclusive<u16> = 3000..=4999;
const MAX_REASON_BYTES: usize = 123;

/// A socket's fields.
mod field {
    pub(crate) use crate::modules::keys::URL;
    pub(super) const STATE: &str = "readyState";
    pub(super) const BINARY_TYPE: &str = "binaryType";
    pub(super) const PROTOCOL: &str = "protocol";
    pub(super) const EXTENSIONS: &str = "extensions";
    pub(super) const PROTOCOLS: &str = "protocols";
    pub(super) const KEY: &str = "key";
    pub(super) const REQUEST: &str = "request";
    pub(super) const SOCKET: &str = "socket";
    pub(super) const PENDING: &str = "pending";
    pub(super) const FRAGMENTS: &str = "fragments";
    pub(super) const FRAGMENT_OPCODE: &str = "fragmentOpcode";
    pub(super) const CLOSE_SENT: &str = "closeSent";
    pub(super) const CLOSE_RECEIVED: &str = "closeReceived";
    pub(super) const CODE: &str = "code";
    pub(crate) use crate::modules::keys::REASON;
    pub(super) const OBJECT: &str = "object";
}
use field::*;

fn dom_exception(c: &mut Context<'_>, message: &str, name: &str) -> RootedError {
    let message = c.string_rooted(message);
    let name = c.string_rooted(name);
    match crate::modules::dom_exception_shared_vm::create(c, message, name) {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

fn slots(c: &mut Context<'_>, this: RootId) -> Outcome {
    match crate::modules::private_slots::read(c, this, SLOT)? {
        Some(state) => Ok(state),
        None => {
            let error = c.type_error_rooted("Illegal invocation")?;
            crate::modules::node_errors_shared_vm::decorate_type_error(
                c,
                error,
                crate::modules::codes::INVALID_THIS,
            )?;
            Err(c.throw(error))
        }
    }
}

fn object_of(c: &mut Context<'_>, state: RootId) -> Outcome {
    get(c, state, OBJECT)
}

fn dispatch(c: &mut Context<'_>, state: RootId, event: RootId) -> Result<(), RootedError> {
    let target = object_of(c, state)?;
    call_method(c, target, "dispatchEvent", &[event]).map(drop)
}

fn fire_close(
    c: &mut Context<'_>,
    state: RootId,
    clean: bool,
    code: f64,
    reason: RootId,
) -> Result<(), RootedError> {
    put_num(c, state, STATE, CLOSED)?;
    let clean = c.boolean(clean);
    let code = c.number(code);
    let init = literal(c, &["wasClean", "code", "reason"], &[clean, code, reason])?;
    let event = events::create(c, Event::Close, "close", init)?;
    dispatch(c, state, event)
}

/// "Fail the WebSocket connection": an `error` event, then an unclean close.
fn fail(c: &mut Context<'_>, state: RootId, message: &str) -> Result<(), RootedError> {
    if num(c, state, STATE)? == CLOSED {
        return Ok(());
    }
    put_num(c, state, STATE, CLOSED)?;
    let socket = get(c, state, SOCKET)?;
    if !is_undefined(c, socket) {
        call_method(c, socket, "destroy", &[])?;
    }
    let message = c.string_rooted(message);
    let init = literal(c, &["message"], &[message])?;
    let error = events::create(c, Event::Error, "error", init)?;
    dispatch(c, state, error)?;
    let empty = c.string_rooted("");
    fire_close(c, state, false, ABNORMAL, empty)
}

fn send_frame(
    c: &mut Context<'_>,
    state: RootId,
    opcode: u8,
    payload: &[u8],
) -> Result<(), RootedError> {
    let socket = get(c, state, SOCKET)?;
    if is_undefined(c, socket) {
        return Ok(());
    }
    let frame = crate::modules::buffer_shared_vm::from_vec(c, encode_frame(opcode, payload))?;
    call_method(c, socket, "write", &[frame]).map(drop)
}

fn on_data(c: &mut Context<'_>, state: RootId, chunk: RootId) -> Result<(), RootedError> {
    let pending = get(c, state, PENDING)?;
    let mut bytes = if is_undefined(c, pending) {
        Vec::new()
    } else {
        c.view_bytes_rooted(pending).unwrap_or_default()
    };
    bytes.extend(c.view_bytes_rooted(chunk).unwrap_or_default());
    let mut consumed = 0;
    loop {
        match parse_frame(&bytes[consumed..]) {
            Ok(Some((fin, opcode, payload, size))) => {
                consumed += size;
                handle_frame(c, state, fin, opcode, payload)?;
                if num(c, state, STATE)? == CLOSED {
                    return Ok(());
                }
            }
            Ok(None) => break,
            Err(message) => return fail(c, state, message),
        }
    }
    let rest = c.uint8_array_from_rooted(bytes[consumed..].to_vec())?;
    put(c, state, PENDING, rest)
}

fn handle_frame(
    c: &mut Context<'_>,
    state: RootId,
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
) -> Result<(), RootedError> {
    match opcode {
        PING => send_frame(c, state, PONG, &payload),
        PONG => Ok(()),
        CLOSE if web::flag(c, state, CLOSE_RECEIVED)? => Ok(()),
        CLOSE => handle_close_frame(c, state, &payload),
        TEXT | BINARY | CONTINUATION => handle_data_frame(c, state, fin, opcode, payload),
        _ => fail(c, state, "Received unknown opcode."),
    }
}

/// A server's close frame: record its code and reason, echo a close once, then end the socket.
fn handle_close_frame(
    c: &mut Context<'_>,
    state: RootId,
    payload: &[u8],
) -> Result<(), RootedError> {
    let (code, reason) = if payload.len() >= size_of::<u16>() {
        (
            f64::from(u16::from_be_bytes([payload[0], payload[1]])),
            String::from_utf8_lossy(&payload[size_of::<u16>()..]).into_owned(),
        )
    } else {
        (NO_STATUS, String::new())
    };
    web::put_flag(c, state, CLOSE_RECEIVED, true)?;
    put_num(c, state, CODE, code)?;
    let reason = c.string_rooted(&reason);
    put(c, state, REASON, reason)?;
    if !web::flag(c, state, CLOSE_SENT)? {
        web::put_flag(c, state, CLOSE_SENT, true)?;
        let echoed = (code != NO_STATUS).then_some(code as u16);
        send_frame(c, state, CLOSE, &close_payload(echoed, ""))?;
    }
    put_num(c, state, STATE, CLOSING)?;
    let socket = get(c, state, SOCKET)?;
    call_method(c, socket, "end", &[]).map(drop)
}

/// A text or binary frame, joined with its fragments into one message.
fn handle_data_frame(
    c: &mut Context<'_>,
    state: RootId,
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
) -> Result<(), RootedError> {
    let fragments = get(c, state, FRAGMENTS)?;
    let mut message = if is_undefined(c, fragments) {
        Vec::new()
    } else {
        c.view_bytes_rooted(fragments).unwrap_or_default()
    };
    if opcode != CONTINUATION {
        put_num(c, state, FRAGMENT_OPCODE, f64::from(opcode))?;
    }
    message.extend(payload);
    if !fin {
        let fragments = c.uint8_array_from_rooted(message)?;
        return put(c, state, FRAGMENTS, fragments);
    }
    let undefined = c.undefined();
    put(c, state, FRAGMENTS, undefined)?;
    let kind = num(c, state, FRAGMENT_OPCODE)? as u8;
    deliver(c, state, kind, message)
}

/// The close code `close(code)` sends: `None` when absent, else a code `close` accepts.
fn close_code(c: &mut Context<'_>, value: RootId) -> Result<Option<u16>, RootedError> {
    if is_undefined(c, value) {
        return Ok(None);
    }
    let number = c.to_number(value)?;
    let number = if number.is_finite() {
        number.trunc().rem_euclid(f64::from(u16::MAX) + 1.0) as u16
    } else {
        0
    };
    if number != NORMAL && !APPLICATION_CODES.contains(&number) {
        return Err(dom_exception(c, "invalid code", "InvalidAccessError"));
    }
    Ok(Some(number))
}

/// The close reason `close(_, reason)` sends, at most `MAX_REASON_BYTES` long.
fn close_reason(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let reason = if is_undefined(c, value) {
        String::new()
    } else {
        String::from_utf16_lossy(&c.to_string_code_units(value)?)
    };
    if reason.len() > MAX_REASON_BYTES {
        return Err(dom_exception(
            c,
            &format!(
                "Reason must be less than {MAX_REASON_BYTES} bytes; received {}",
                reason.len()
            ),
            "SyntaxError",
        ));
    }
    Ok(reason)
}

fn close(c: &mut Context<'_>, state: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let (code_arg, reason_arg) = (arg(c, args, 0), arg(c, args, 1));
    let code = close_code(c, code_arg)?;
    let reason = close_reason(c, reason_arg)?;
    let ready_state = num(c, state, STATE)?;
    if ready_state == CLOSING || ready_state == CLOSED {
        return Ok(());
    }
    if ready_state == CONNECTING {
        let request = get(c, state, REQUEST)?;
        call_method(c, request, "destroy", &[])?;
        return fail(c, state, "Connection was closed before it was established.");
    }
    web::put_flag(c, state, CLOSE_SENT, true)?;
    let code = code.or_else(|| (!reason.is_empty()).then_some(NORMAL));
    send_frame(c, state, CLOSE, &close_payload(code, &reason))?;
    put_num(c, state, STATE, CLOSING)
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    match member {
        Member::Construct => construct(c, args),
        Member::Close => {
            let state = slots(c, this)?;
            close(c, state, args)?;
            Ok(c.undefined())
        }
        Member::Send => send_data(c, this, args),
        Member::ReadyState
        | Member::BufferedAmount
        | Member::Url
        | Member::Extensions
        | Member::Protocol
        | Member::GetBinaryType => read_attribute(c, this, member),
        Member::SetBinaryType => set_binary_type(c, this, args),
        Member::GetHandler | Member::SetHandler => handler_attribute(c, this, args, member),
        Member::OnUpgrade
        | Member::OnResponse
        | Member::OnRequestError
        | Member::OnSocketError
        | Member::OnData
        | Member::OnSocketClose => socket_event(c, member, args),
    }
}

/// The read-only attributes. `BufferedAmount` is always zero: nothing is buffered.
fn read_attribute(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    let state = slots(c, this)?;
    let name = match member {
        Member::ReadyState => STATE,
        Member::Url => URL,
        Member::Extensions => EXTENSIONS,
        Member::Protocol => PROTOCOL,
        Member::GetBinaryType => BINARY_TYPE,
        Member::Construct
        | Member::Close
        | Member::Send
        | Member::BufferedAmount
        | Member::GetHandler
        | Member::SetHandler
        | Member::SetBinaryType
        | Member::OnUpgrade
        | Member::OnResponse
        | Member::OnRequestError
        | Member::OnData
        | Member::OnSocketClose
        | Member::OnSocketError => return Ok(c.number(0.0)),
    };
    get(c, state, name)
}

fn set_binary_type(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    let value = arg(c, args, 0);
    let text = c.to_string(value)?;
    if BINARY_TYPES.contains(&text.as_str()) {
        let value = c.string_rooted(&text);
        put(c, state, BINARY_TYPE, value)?;
    }
    Ok(c.undefined())
}

/// The `on*` handler attributes, each one an event handler of the socket's event target.
fn handler_attribute(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let state = slots(c, this)?;
    let [index] = captured(c)?;
    let (name, kind) = HANDLERS[c.to_number(index)? as usize];
    if member == Member::GetHandler {
        return crate::modules::event_target_shared_vm::event_handler(c, state, name);
    }
    let value = arg(c, args, 0);
    crate::modules::event_target_shared_vm::set_event_handler(c, this, state, name, kind, value)?;
    Ok(c.undefined())
}

/// The callbacks the socket and its request call back into.
fn socket_event(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    let [state] = captured(c)?;
    match member {
        Member::OnUpgrade => {
            let (message, socket, head) = (
                arg(c, args, 0),
                arg(c, args, 1),
                arg(c, args, UPGRADE_HEAD_ARG),
            );
            on_upgrade(c, state, message, socket, head)?;
        }
        Member::OnResponse => {
            let message = arg(c, args, 0);
            call_method(c, message, "resume", &[])?;
            fail(c, state, "Received network error or non-101 status code.")?;
        }
        Member::OnRequestError | Member::OnSocketError => {
            let error = arg(c, args, 0);
            let message = if is_nullish(c, error) {
                String::new()
            } else {
                let message = get(c, error, "message")?;
                c.to_string(message)?
            };
            fail(c, state, &message)?;
        }
        Member::OnData => {
            let data = arg(c, args, 0);
            on_data(c, state, data)?
        }
        Member::Construct
        | Member::Close
        | Member::Send
        | Member::ReadyState
        | Member::BufferedAmount
        | Member::Url
        | Member::Extensions
        | Member::Protocol
        | Member::GetHandler
        | Member::SetHandler
        | Member::GetBinaryType
        | Member::SetBinaryType
        | Member::OnSocketClose => on_socket_close(c, state)?,
    }
    Ok(c.undefined())
}

/// The socket's `close`: a clean close when both close frames were exchanged.
fn on_socket_close(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    if num(c, state, STATE)? == CLOSED {
        return Ok(());
    }
    let clean = web::flag(c, state, CLOSE_SENT)? && web::flag(c, state, CLOSE_RECEIVED)?;
    let code = if clean {
        num(c, state, CODE)?
    } else {
        ABNORMAL
    };
    let reason = if clean {
        get(c, state, REASON)?
    } else {
        c.string_rooted("")
    };
    fire_close(c, state, clean, code, reason)
}
