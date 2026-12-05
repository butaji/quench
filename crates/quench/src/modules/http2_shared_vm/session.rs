//! `Http2Session`, `ServerHttp2Session` and `ClientHttp2Session` (lib/internal/http2/core.js):
//! an EventEmitter bound to one socket, whose bytes feed the session's `Connection` and whose
//! events `drive` delivers as Node's session and stream callbacks do.
//!
//! The session's host functions are routed family by family (`routes`); each family's module
//! holds the bodies it answers.

#[path = "session/control.rs"]
mod control;
#[path = "session/delivery.rs"]
mod delivery;
#[path = "session/dial.rs"]
mod dial;
#[path = "session/events.rs"]
mod events;
#[path = "session/install.rs"]
mod install;
#[path = "session/lifecycle.rs"]
mod lifecycle;
#[path = "session/properties.rs"]
mod properties;
#[path = "session/requests.rs"]
mod requests;
#[path = "session/routes.rs"]
mod routes;
#[path = "session/socket.rs"]
mod socket;
#[path = "session/teardown.rs"]
mod teardown;
#[path = "session/timers.rs"]
mod timers;

pub(super) use delivery::drive;
pub(super) use dial::connect;
pub(super) use events::release_to_local;
pub(super) use install::build;
pub(super) use teardown::maybe_destroy_closure;
pub(super) use timers::{set_timeout, update_timer};

use super::connection::{Category, Connection, Event, Refusal, Role};
use super::faults::{Fault, NghttpCode};
use super::frame::{self, ErrorCode, flags};
use super::hpack::Field;
use super::stream::{self, stream_flags};
use super::{
    Class, SessionHandle, Slot, assert_is_object, assign, bound, buffer, class, class_methods,
    closure, emit_next_tick, get_slot, handle_of, has_flag, headers, inspect_as, install_inspect,
    latin1, latin1_string, number_text, proxy, proxy_handler, put_slot, put_slot_bool,
    put_slot_number, set_class, set_flag, set_immediate, slot_number, slot_truthy, spread, throw,
    types_expectation, url, validate_boolean, validate_function, validate_integer, validate_number,
    with_state,
};
use crate::modules::host_members::{accessors, captured, constructor, current, members};
use crate::modules::http2_shared_vm::compat::INFORMATIONAL;
use crate::modules::js::{
    Context, Outcome, call_method, get, is_null, is_nullish, is_undefined, put,
};
use crate::modules::stream_shared_vm::{attempt, emit, next_tick, on, once, truthy_member};
use quench_runtime::{RootId, RootedError};

/// Node's `NGHTTP2_SESSION_SERVER` and `NGHTTP2_SESSION_CLIENT`, a session's `type`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionType {
    Server = 0,
    Client = 1,
}

impl SessionType {
    fn role(self) -> Role {
        match self {
            Self::Server => Role::Server,
            Self::Client => Role::Client,
        }
    }
}

/// A session's `kState.flags`.
pub(super) mod session_flags {
    pub(crate) const READY: u32 = 0x1;
    pub(crate) const CLOSED: u32 = 0x2;
    pub(in super::super) const DESTROYED: u32 = 0x4;
}

/// A request head waiting for its session to connect.
pub(crate) struct PendingRequest {
    pub(super) fields: Vec<Field>,
    pub(super) end_stream: bool,
    pub(super) want_trailers: bool,
}

/// The ports `connect` defaults to by scheme.
const HTTP_PORT: &str = "80";
const HTTPS_PORT: &str = "443";
const HTTP_PROTOCOL: &str = "http:";
const HTTPS_PROTOCOL: &str = "https:";
/// The ALPN identifier of HTTP/2 over cleartext.
const H2C: &str = "h2c";
/// The largest stream id `setNextStreamID` accepts.
const MAX_STREAMS: f64 = u32::MAX as f64;
/// ALTSVC values and origins share the frame's payload limit (`kMaxALTSVC`).
const MAX_ALTSVC: usize = (1 << 14) - 2;
/// The `goaway` arguments: the code, the last stream id and the opaque data.
const GOAWAY_ARGUMENTS: usize = 3;
/// The position of `goaway`'s opaque data argument.
const GOAWAY_DATA: usize = 2;
/// The `value` argument of a `Proxy` set trap, after its target and property.
const TRAP_VALUE: usize = 2;
/// The `server` argument of `ServerHttp2Session`, after its options and socket.
const SERVER_ARGUMENT: usize = 2;
/// The stream argument of a capture rejection, after its error and event.
const REJECTION_STREAM: usize = 2;
/// The socket argument of `new Http2Session(type, options, socket)`.
const SOCKET_ARGUMENT: usize = 2;

members!(
    Member,
    "http2Session",
    [
        Construct,
        ServerConstruct,
        ClientConstruct,
        Encrypted,
        AlpnProtocol,
        OriginSet,
        Connecting,
        Closed,
        Destroyed,
        Socket,
        Type,
        GoawayCode,
        GoawayLastStreamId,
        PendingSettingsAck,
        State,
        LocalSettings,
        RemoteSettings,
        Server,
        SetNextStreamId,
        SetLocalWindowSize,
        Ping,
        Settings,
        Goaway,
        Destroy,
        Close,
        Ref,
        Unref,
        SetTimeout,
        OnTimeout,
        CaptureRejection,
        Altsvc,
        Origin,
        Request,
        /// `socketOnError` and `socketOnClose`, on the bound socket.
        SocketError,
        SocketClose,
        /// The socket's data, read into the connection.
        SocketData,
        /// `setupHandle`, once the socket connects.
        Setup,
        /// `submitSettings` and `submitGoaway`, deferred until the session connects.
        SubmitSettings,
        SubmitGoaway,
        /// `requestOnConnect`, and the pending requests' shared `connect` listener.
        RequestOnConnect,
        RunPendingRequests,
        /// `requestOnError(error)`: the stream of a request its session refused.
        RequestFailed,
        /// `emitClose(session, error)`.
        EmitClose,
        /// `finishSessionClose`'s `socket.end` callback and its deferred `socket.destroy`.
        SocketEnded,
        DestroySocket,
        /// A ping callback answered with `ERR_HTTP2_PING_CANCEL`.
        PingCancelled,
        /// The scheduled write of the session's queued frames.
        FlushWrites,
        /// The tick delivering the session's next event.
        ContinueDelivery,
        /// `session[kMaybeDestroy]()`, deferred from a stream's destruction.
        MaybeDestroy,
        /// The timer of `setTimeout`, calling the target's `_onTimeout`.
        TimerFired,
        /// A request's abort signal listener.
        RequestAborted,
        Inspect,
        /// The `get`, `set` and `getPrototypeOf` traps of `session.socket` (`proxySocketHandler`).
        ProxyGet,
        ProxySet,
        ProxyPrototype,
    ]
);

/// The socket members `session.socket` answers with the session's own.
const SESSION_OWNED: [&str; 4] = ["setTimeout", "ref", "unref", "destroy"];
/// The socket members `session.socket` refuses: the session alone reads and writes it.
const SOCKET_MANIPULATION: [&str; 9] = [
    "emit",
    "end",
    "pause",
    "read",
    "resume",
    "write",
    "setEncoding",
    "setKeepAlive",
    "setNoDelay",
];

/// A host call's arguments as they are read: an absent argument is `undefined`.
#[derive(Clone, Copy)]
pub(super) struct Arguments<'a> {
    values: &'a [RootId],
    undefined: RootId,
}

impl Arguments<'_> {
    fn at(self, index: usize) -> RootId {
        self.values.get(index).copied().unwrap_or(self.undefined)
    }
}

/// The session's host function the running call is: the route chain answers it by family.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let args = Arguments {
        values: args,
        undefined,
    };
    let member = current::<Member>(c)?;
    routes::construction(c, this, args, member)
}

/// The session type a constructor or setup argument names by its number.
fn session_type_value(c: &mut Context<'_>, value: RootId) -> Result<SessionType, RootedError> {
    Ok(if c.to_number(value)? == SessionType::Server as u8 as f64 {
        SessionType::Server
    } else {
        SessionType::Client
    })
}

fn out_of_range(
    c: &mut Context<'_>,
    name: &str,
    range: &str,
    value: RootId,
) -> Result<RootedError, RootedError> {
    let received = crate::modules::util_shared_vm::range_error_received(c, value)?;
    let message =
        format!("The value of \"{name}\" is out of range. It must be {range}. Received {received}");
    Ok(crate::modules::http_shared_vm::throw_coded(
        c,
        crate::modules::http_shared_vm::ErrorClass::RangeError,
        crate::modules::codes::OUT_OF_RANGE,
        &message,
    ))
}

/// Node's `AbortError` with `cause`.
fn abort_error(c: &mut Context<'_>, cause: RootId) -> Outcome {
    let error = c.error_rooted("The operation was aborted")?;
    let name = c.string_rooted("AbortError");
    put(c, error, "name", name)?;
    let code = c.string_rooted("ABORT_ERR");
    put(c, error, "code", code)?;
    let key = c.string_rooted("cause");
    c.define_data_property_rooted(error, key, cause, true, false, true)?;
    Ok(error)
}

pub(super) fn closed(c: &mut Context<'_>, session: RootId) -> Result<bool, RootedError> {
    has_flag(c, session, session_flags::CLOSED)
}

pub(super) fn destroyed(c: &mut Context<'_>, session: RootId) -> Result<bool, RootedError> {
    has_flag(c, session, session_flags::DESTROYED)
}

fn connecting(c: &mut Context<'_>, session: RootId) -> Result<bool, RootedError> {
    Ok(!has_flag(c, session, session_flags::READY)?)
}

fn ensure_live(c: &mut Context<'_>, session: RootId) -> Result<(), RootedError> {
    if destroyed(c, session)? {
        return Err(throw(c, Fault::InvalidSession, &[]));
    }
    Ok(())
}

pub(super) fn session_type(
    c: &mut Context<'_>,
    session: RootId,
) -> Result<SessionType, RootedError> {
    let value = slot_number(c, session, Slot::Type)?;
    Ok(if value == SessionType::Server as u8 as f64 {
        SessionType::Server
    } else {
        SessionType::Client
    })
}

/// Run `f` over the session's connection, when it has one.
pub(super) fn with_connection<T>(
    c: &mut Context<'_>,
    session: RootId,
    f: impl FnOnce(&mut Connection) -> T,
) -> Result<Option<T>, RootedError> {
    let Some(key) = handle_of(c, session)? else {
        return Ok(None);
    };
    Ok(with_state(c, |state| {
        state
            .sessions
            .get_mut(&key)
            .and_then(|handle| handle.connection.as_mut())
            .map(f)
    }))
}

/// The objects of the session's streams with ids and of its pending streams.
pub(super) fn stream_objects(
    c: &mut Context<'_>,
    session: RootId,
) -> Result<(Vec<RootId>, Vec<RootId>), RootedError> {
    let Some(key) = handle_of(c, session)? else {
        return Ok((Vec::new(), Vec::new()));
    };
    Ok(with_state(c, |state| {
        let Some(handle) = state.sessions.get(&key) else {
            return (Vec::new(), Vec::new());
        };
        let mut ids: Vec<(&u32, &u64)> = handle.streams.iter().collect();
        ids.sort();
        let open = ids
            .into_iter()
            .filter_map(|(_, key)| state.streams.get(key))
            .map(|stream| stream.object)
            .collect();
        let pending = handle
            .pending
            .iter()
            .filter_map(|key| state.streams.get(key))
            .map(|stream| stream.object)
            .collect();
        (open, pending)
    }))
}

/// The stream object for protocol stream `id`, while it is live.
pub(super) fn stream_object(
    c: &mut Context<'_>,
    session: RootId,
    id: u32,
) -> Result<Option<RootId>, RootedError> {
    let Some(key) = handle_of(c, session)? else {
        return Ok(None);
    };
    Ok(with_state(c, |state| {
        let stream = state.sessions.get(&key)?.streams.get(&id)?;
        state.streams.get(stream).map(|stream| stream.object)
    }))
}
