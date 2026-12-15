//! `ServerResponse` and `Server` (lib/_http_server.js): the connection listener attaches a
//! request parser to each socket, answers each parsed request with a response, queues
//! pipelined responses, and keeps the connection alive, upgrades it or closes it. The members
//! route to the families in the children: `response`, `finish`, `options`, `connections`,
//! `socket` and `incoming`.

#[path = "server/connections.rs"]
mod connections;
#[path = "server/finish.rs"]
mod finish;
#[path = "server/incoming.rs"]
mod incoming;
#[path = "server/options.rs"]
mod options;
#[path = "server/response.rs"]
mod response;
#[path = "server/socket.rs"]
mod socket;

pub(crate) use connections::pre_close;
pub(crate) use incoming::on_incoming;
pub(crate) use options::{
    build_server, create_server, initialize_server, install_server_methods, server_options,
    store_options,
};
pub(crate) use response::build_response;
pub(crate) use socket::connection_listener;

use self::connections::{
    check_captured, close_all_connections, close_idle_connections, close_server, track_connections,
};
use self::finish::finished_captured;
use self::incoming::clear_incoming;
use self::options::{construct_server, set_timeout, should_upgrade};
use self::response::{
    assign_socket, construct_response, detach_socket, emit_captured_close, implicit_header,
    write_continue, write_early_hints, write_head, write_processing,
};
use self::socket::{
    pending_data, response_closed, socket_close_captured, socket_data_captured,
    socket_drain_captured, socket_end_captured, socket_error_captured, socket_timeout_captured,
};
use super::outgoing::{self, has_token};
use super::parser::{HeadOutcome, Kind};
use super::parsing::{self, Executed, HEADER_LINES_PER_PAIR};
use super::{
    captured, class, coded, connection_reset, constructor, current, format, function, get_slot,
    methods, put_slot, throw_coded, Class, ErrorClass, Module, Slot, MAX_SAFE_INTEGER,
};
use crate::modules::host_member_groups::member_groups;
use crate::modules::js::{
    arg, call_method, get, is_nullish, is_string, is_undefined, put, Context, Outcome,
};
use crate::modules::stream_shared_vm::{
    emit, listener_count, next_tick, number, on, once, put_bool, put_number, remove_listener,
    truthy_member,
};
use crate::{modules::http_protocol::STATUS_CODES, modules::js::node_state};
use quench_runtime::{RootId, RootedError};

crate::modules::host_members::members!(
    Member,
    "httpServer",
    [
        ResponseConstruct,
        ResponseFinish,
        AssignSocket,
        DetachSocket,
        WriteContinue,
        WriteProcessing,
        WriteEarlyHints,
        ImplicitHeader,
        WriteHead,
        ServerConstruct,
        Close,
        CloseAllConnections,
        CloseIdleConnections,
        SetTimeout,
        /// `[Symbol.asyncDispose]()`: the promise of `close`.
        AsyncDispose,
        /// `onServerResponseClose`, on the socket.
        OnResponseClose,
        /// `emitCloseNT(res)`.
        EmitClose,
        /// `socketOnData`, `socketOnEnd`, `socketOnClose`, `socketOnDrain`, `socketOnError` and
        /// `socketOnTimeout`, each over its connection's server, socket and state.
        SocketData,
        SocketEnd,
        SocketClose,
        SocketDrain,
        SocketError,
        SocketTimeout,
        /// `updateOutgoingData(socket, state, delta)`.
        PendingData,
        /// `resOnFinish(req, res, socket, state, server)`.
        ResponseFinished,
        /// `clearIncoming(req)`, on the request's `end`.
        ClearIncoming,
        /// `setupConnectionsTracking`, on `listening`.
        TrackConnections,
        /// `checkConnections`, on the tracking interval.
        CheckConnections,
        /// The default `shouldUpgradeCallback`: whether the server listens for `upgrade`.
        ShouldUpgrade,
    ]
);

/// The connection's bookkeeping fields (`connectionListenerInternal`'s `state`).
const STATE_OUTGOING: &str = "outgoing";
const STATE_INCOMING: &str = "incoming";
const STATE_OUTGOING_DATA: &str = "outgoingData";
const STATE_REQUESTS: &str = "requestsCount";
const STATE_KEEP_ALIVE_TIMEOUT_SET: &str = "keepAliveTimeoutSet";
/// The listeners the connection installs, kept for removal on upgrade.
const STATE_LISTENERS: [(&str, &str); 6] = [
    ("data", "onData"),
    ("end", "onEnd"),
    ("close", "onClose"),
    ("drain", "onDrain"),
    ("error", "onError"),
    ("timeout", "onTimeout"),
];

/// Node's `Server` option defaults, in milliseconds.
const DEFAULT_REQUEST_TIMEOUT: f64 = 300_000.0;
const DEFAULT_HEADERS_TIMEOUT: f64 = 60_000.0;
const DEFAULT_KEEP_ALIVE_TIMEOUT: f64 = 5_000.0;
const DEFAULT_KEEP_ALIVE_TIMEOUT_BUFFER: f64 = 1_000.0;
const DEFAULT_CONNECTIONS_CHECKING_INTERVAL: f64 = 30_000.0;
/// The status codes `ServerResponse` assigns itself.
const STATUS_OK: u16 = 200;
const STATUS_CONTINUE: u16 = 100;
const STATUS_PROCESSING: u16 = 102;
const STATUS_EARLY_HINTS: u16 = 103;
const STATUS_BAD_REQUEST: u16 = 400;
const STATUS_REQUEST_TIMEOUT: u16 = 408;
const STATUS_PAYLOAD_TOO_LARGE: u16 = 413;
const STATUS_EXPECTATION_FAILED: u16 = 417;
const STATUS_HEADER_FIELDS_TOO_LARGE: u16 = 431;
const STATUS_SERVICE_UNAVAILABLE: u16 = 503;
const STATUS_NO_CONTENT: u16 = 204;
const STATUS_NOT_MODIFIED: u16 = 304;
const STATUS_RANGE: std::ops::RangeInclusive<f64> = 100.0..=999.0;
const INFORMATIONAL: std::ops::RangeInclusive<f64> = 100.0..=199.0;
/// The server's diagnostics channels (lib/_http_server.js).
const REQUEST_START_CHANNEL: &str = "http.server.request.start";
const RESPONSE_CREATED_CHANNEL: &str = "http.server.response.created";
const RESPONSE_FINISH_CHANNEL: &str = "http.server.response.finish";

fn reason(status: u16) -> &'static str {
    STATUS_CODES
        .iter()
        .find(|(code, _)| *code == status)
        .map_or("unknown", |(_, reason)| reason)
}

/// A status line with `Connection: close` and no body, as a server answers what it cannot
/// serve.
fn closing_response(status: u16) -> String {
    format!(
        "HTTP/1.1 {status} {}\r\nConnection: close\r\n\r\n",
        reason(status)
    )
}

/// Publish an exchange's members (`request`, `response`, then `socket` and `server` where
/// the channel carries them) on `channel` when it has subscribers.
fn publish_exchange(
    c: &mut Context<'_>,
    channel: &str,
    members: &[(&str, RootId)],
) -> Result<(), RootedError> {
    if !crate::modules::diagnostics_channel_shared_vm::channel_has_subscribers(
        &node_state(c).borrow(),
        channel,
    ) {
        return Ok(());
    }
    let message = c.object_rooted()?;
    for &(name, value) in members {
        put(c, message, name, value)?;
    }
    crate::modules::diagnostics_channel_shared_vm::publish_named(c, channel, message)
}

/// A member whose effect leaves `undefined` as its value.
fn unit(
    c: &mut Context<'_>,
    effect: impl FnOnce(&mut Context<'_>) -> Result<(), RootedError>,
) -> Outcome {
    effect(c)?;
    Ok(c.undefined())
}

/// The member the running function is, routed to its family.
member_groups! {
    enum ServerGroup for Member {
        Response(ResponseMember) => [
            ResponseConstruct, ResponseFinish, AssignSocket, DetachSocket, WriteContinue,
            WriteProcessing, WriteEarlyHints, ImplicitHeader, WriteHead,
        ],
        Server(ServerMember) => [
            ServerConstruct, Close, CloseAllConnections, CloseIdleConnections, SetTimeout,
            AsyncDispose, TrackConnections, CheckConnections, ShouldUpgrade,
        ],
        Socket(SocketMember) => [
            OnResponseClose, EmitClose, SocketData, SocketEnd, SocketClose, SocketDrain, SocketError,
            SocketTimeout, PendingData,
        ],
        Unit(UnitMember) => [ResponseFinished, ClearIncoming],
    }
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match ServerGroup::of(current::<Member>(c)?) {
        ServerGroup::Response(member) => response_member(c, this, args, member),
        ServerGroup::Server(member) => server_member(c, this, args, member),
        ServerGroup::Socket(member) => socket_member(c, this, args, member),
        ServerGroup::Unit(UnitMember::ResponseFinished) => unit(c, finished_captured),
        ServerGroup::Unit(UnitMember::ClearIncoming) => unit(c, |c| clear_incoming(c, this)),
    }
}

/// The `ServerResponse` members.
fn response_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: ResponseMember) -> Outcome {
    match member {
        ResponseMember::ResponseConstruct => unit(c, |c| construct_response(c, this, args)),
        ResponseMember::ResponseFinish => unit(c, |c| emit(c, this, "prefinish", &[]).map(drop)),
        ResponseMember::AssignSocket => unit(c, |c| assign_socket(c, this, args)),
        ResponseMember::DetachSocket => unit(c, |c| detach_socket(c, this, args)),
        ResponseMember::WriteContinue => unit(c, |c| write_continue(c, this, args)),
        ResponseMember::WriteProcessing => unit(c, |c| write_processing(c, this, args)),
        ResponseMember::WriteEarlyHints => unit(c, |c| write_early_hints(c, this, args)),
        ResponseMember::ImplicitHeader => unit(c, |c| implicit_header(c, this)),
        ResponseMember::WriteHead => write_head(c, this, args),
    }
}

/// The `Server` members.
fn server_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: ServerMember) -> Outcome {
    match member {
        ServerMember::ServerConstruct => construct_server(c, this, args),
        ServerMember::Close => close_server(c, this, args),
        ServerMember::CloseAllConnections => unit(c, |c| close_all_connections(c, this)),
        ServerMember::CloseIdleConnections => unit(c, |c| close_idle_connections(c, this)),
        ServerMember::SetTimeout => set_timeout(c, this, args),
        ServerMember::AsyncDispose => crate::modules::util_module_shared_vm::close_promise(c, this),
        ServerMember::TrackConnections => unit(c, |c| track_connections(c, this)),
        ServerMember::CheckConnections => unit(c, check_captured),
        ServerMember::ShouldUpgrade => should_upgrade(c, this),
    }
}

/// The connection's socket members.
fn socket_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: SocketMember) -> Outcome {
    match member {
        SocketMember::OnResponseClose => unit(c, |c| response_closed(c, this)),
        SocketMember::EmitClose => unit(c, emit_captured_close),
        SocketMember::SocketData => unit(c, |c| socket_data_captured(c, args)),
        SocketMember::SocketEnd => unit(c, socket_end_captured),
        SocketMember::SocketClose => unit(c, socket_close_captured),
        SocketMember::SocketDrain => unit(c, socket_drain_captured),
        SocketMember::SocketError => unit(c, |c| socket_error_captured(c, args)),
        SocketMember::SocketTimeout => unit(c, socket_timeout_captured),
        SocketMember::PendingData => unit(c, |c| pending_data(c, args)),
    }
}
