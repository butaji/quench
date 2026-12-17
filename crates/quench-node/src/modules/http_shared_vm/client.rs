//! `ClientRequest` (lib/_http_client.js): an `OutgoingMessage` that renders a request head,
//! takes a socket from its agent (or a connection of its own), and reads the response with
//! a response parser, handing a reusable socket back to the agent.

#[path = "client/connect.rs"]
mod connect;
#[path = "client/construct.rs"]
mod construct;
#[path = "client/deferred.rs"]
mod deferred;
#[path = "client/dispatch.rs"]
mod dispatch;
#[path = "client/head.rs"]
mod head;
#[path = "client/options.rs"]
mod options;
#[path = "client/response.rs"]
mod response;
#[path = "client/socket.rs"]
mod socket;
#[path = "client/timers.rs"]
mod timers;

pub(crate) use self::construct::construct;
pub(crate) use self::dispatch::member;
pub(crate) use self::response::on_incoming;

use super::outgoing;
use super::parser::{is_informational, HeadOutcome, Kind};
use super::parsing::{self, Executed};
use super::{
    captured, class, connection_reset, current, format, function, get_slot, put_slot, Class, Slot,
};
use crate::modules::http_shared_vm::agent::DEFAULT_PORT;
use crate::modules::js::{
    arg, call_method, get, is_nullish, is_string, is_undefined, put, Context, Outcome,
    THIRD_ARGUMENT,
};
use crate::modules::node_errors_shared_vm::{throw_coded, ErrorClass};
use crate::modules::stream_shared_vm::{
    emit, listener_count, next_tick, number, on, once, put_bool, remove_listener, truthy_member,
};
use quench_runtime::{RootId, RootedError};

crate::modules::host_members::members!(
    Member,
    "httpClient",
    RequestRoute,
    {
        Request(RequestMember) [Construct, Finish, ImplicitHeader, Abort, Destroy, OnSocket],
        Option(OptionMember) [DeferToConnect, SetTimeout, SetNoDelay, SetSocketKeepAlive, ClearTimeout],
        Socket(SocketMember) [
            /// The socket listeners a request installs: `socketCloseListener`,
            /// `socketErrorListener`, `socketOnEnd`, `socketOnData` and `ondrain`.
            SocketClose,
            SocketError,
            SocketEnd,
            SocketData,
            SocketDrain,
            /// `responseOnTimeout` and `emitRequestTimeout`, on the socket.
            ResponseTimeout,
            RequestTimeout,
            /// `responseOnEnd`, on the response; `requestOnFinish`, on the request.
            ResponseEnd,
            RequestFinish,
        ],
        Tick(TickMember) [
            /// `emitAbortNT(req)`.
            EmitAbort,
            /// `onSocketNT(req, socket, err)`.
            OnSocketTick,
            /// `_destroy(req, err)` once a socket destroyed for a destroyed request finishes.
            SocketDestroyed,
            /// `emitFreeNT(req)`.
            EmitFree,
            /// `listenSocketTimeout`'s `socket` listener.
            ListenSocketTimeout,
            /// `setSocketTimeout(sock, msecs)`, once a socket is assigned or connects.
            SocketSetTimeout,
            /// `_deferToConnect`'s `onSocket` and `callSocketMethod`, each over the request, the
            /// method name and its arguments.
            DeferredOnSocket,
            DeferredCall,
            /// The `createConnection` callback, called at most once.
            ConnectionCreated,
        ],
    }
);

/// The listener functions a client request's classes hold, each run by the member it names.
const LISTENERS: [(Class, Member, &str); 9] = [
    (
        Class::ClientSocketClose,
        Member::SocketClose,
        "socketCloseListener",
    ),
    (
        Class::ClientSocketError,
        Member::SocketError,
        "socketErrorListener",
    ),
    (Class::ClientSocketEnd, Member::SocketEnd, "socketOnEnd"),
    (Class::ClientSocketData, Member::SocketData, "socketOnData"),
    (Class::ClientSocketDrain, Member::SocketDrain, "ondrain"),
    (
        Class::ClientResponseTimeout,
        Member::ResponseTimeout,
        "responseOnTimeout",
    ),
    (
        Class::ClientRequestTimeout,
        Member::RequestTimeout,
        "emitRequestTimeout",
    ),
    (
        Class::ClientResponseEnd,
        Member::ResponseEnd,
        "responseOnEnd",
    ),
    (
        Class::ClientRequestFinish,
        Member::RequestFinish,
        "requestOnFinish",
    ),
];

pub(crate) fn build(c: &mut Context<'_>, outgoing: RootId) -> Outcome {
    let class = super::constructor(c, Member::Construct, "ClientRequest")?;
    crate::modules::stream_shared_vm::inherit(c, class, outgoing)?;
    let prototype = get(c, class, "prototype")?;
    super::methods(
        c,
        prototype,
        &[
            ("_finish", Member::Finish),
            ("_implicitHeader", Member::ImplicitHeader),
            ("abort", Member::Abort),
            ("destroy", Member::Destroy),
            ("onSocket", Member::OnSocket),
            ("_deferToConnect", Member::DeferToConnect),
            ("setTimeout", Member::SetTimeout),
            ("setNoDelay", Member::SetNoDelay),
            ("setSocketKeepAlive", Member::SetSocketKeepAlive),
            ("clearTimeout", Member::ClearTimeout),
        ],
    )?;
    for (which, member, name) in LISTENERS {
        let listener = function(c, member, name, &[])?;
        super::set_class(c, which, listener)?;
    }
    Ok(class)
}

fn header(c: &mut Context<'_>, this: RootId, name: &str) -> Outcome {
    let name = c.string_rooted(name);
    call_method(c, this, "getHeader", &[name])
}

pub(crate) fn implicit_header(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    if truthy_member(c, this, "_header")? {
        return Err(throw_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::HTTP_HEADERS_SENT,
            "Cannot render headers after they are sent to the client",
        ));
    }
    let method = get(c, this, "method")?;
    let path = get(c, this, "path")?;
    let first_line = format!(
        "{} {} HTTP/1.1\r\n",
        c.to_string(method)?,
        c.to_string(path)?
    );
    let headers = get_slot(c, this, Slot::OutHeaders)?;
    outgoing::store_header(c, this, first_line, headers)
}

/// `http.request(url[, options][, callback])`.
pub(crate) fn request(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let class = class(c, Class::ClientRequest)?;
    let values: Vec<RootId> = (0..=THIRD_ARGUMENT)
        .map(|index| arg(c, args, index))
        .collect();
    c.construct_rooted(class, class, &values)
}

/// `http.get(url[, options][, callback])`: a request ended at once.
pub(crate) fn get_request(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let request = request(c, args)?;
    call_method(c, request, "end", &[])?;
    Ok(request)
}
