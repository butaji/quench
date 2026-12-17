//! `Http2Server` and `Http2SecureServer` (lib/internal/http2/core.js): a `net.Server` or
//! `tls.Server` whose connections become `ServerHttp2Session`s, falling back to HTTP/1 for
//! TLS clients that negotiate it when `allowHTTP1` is set.

#[path = "server/members.rs"]
mod members;
#[path = "server/options.rs"]
mod options;
pub(super) use options::{initialize_options, tls_options, validate_session_options};

use super::{class, closure, get_slot, put_slot, Class, Slot};
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::host_members::{captured, constructor, current, members};
use crate::modules::js::{
    call_method, get, is_undefined, put, Context, Outcome, FOURTH_ARGUMENT, THIRD_ARGUMENT,
};
use crate::modules::stream_shared_vm::{
    emit, on, once, put_number, remove_listener, truthy_member,
};
use quench_runtime::{RootId, RootedError};

/// The ALPN identifiers the secure server offers.
const ALPN_H2: &str = "h2";
const ALPN_HTTP1: &str = "http/1.1";
/// What a server answers a client that negotiated no HTTP/2.
const UNKNOWN_PROTOCOL_RESPONSE: &str = "HTTP/1.0 403 Forbidden\r\nContent-Type: text/plain\r\n\r\nMissing ALPN Protocol, expected `h2` to be available.\nIf this is a HTTP request: The server was not configured with the `allowHTTP1` option or a listener for the `unknownProtocol` event.\n";
/// The status `captureRejections` answers a failed request with.
const STATUS_INTERNAL_SERVER_ERROR: f64 = 500.0;

members!(
    Member,
    "http2Server",
    ServerRoute,
    {
        Construct(ConstructMember) [Construct, SecureConstruct],
        Control(ControlMember) [SetTimeout, UpdateSettings, SecureClose],
        Close(CloseMember) [Close, CloseIdleConnections, AsyncDispose],
        Dispose(DisposeMember) [
            /// The `close` callback settling `[Symbol.asyncDispose]()`'s promise.
            Disposed,
            CaptureRejection,
            /// `connectionListener(socket)`.
            Connection,
            /// `setupCompat(ev)`, then `onServerStream` bound to the compatibility classes.
            SetupCompat,
        ],
        Event(EventMember) [
            ServerStream,
            /// The default `shouldUpgradeCallback` of an `allowHTTP1` server.
            ShouldUpgrade,
        ],
        SessionEvent(SessionEventMember) [
            /// The session listeners forwarding to the server.
            SessionStream,
            SessionError,
        ],
        Socket(SocketMember) [
            SessionTimeout,
            /// `onErrorSecureServerSession(err, socket)`.
            TlsClientError,
            /// The unknown-protocol socket timeout and its clearing on `close`.
            UnknownProtocolTimeout,
            ClearUnknownProtocolTimeout,
        ],
    }
);

pub(super) fn build(c: &mut Context<'_>) -> Result<(), RootedError> {
    let net = crate::host::shared_vm::commonjs::net_module(c)?;
    let net_server = get(c, net, "Server")?;
    let server = constructor(c, Member::Construct, "Http2Server")?;
    crate::modules::stream_shared_vm::inherit(c, server, net_server)?;
    let prototype = get(c, server, "prototype")?;
    super::class_methods(
        c,
        prototype,
        &[
            ("setTimeout", Member::SetTimeout),
            ("updateSettings", Member::UpdateSettings),
            ("close", Member::Close),
        ],
    )?;
    define_server_symbols(c, prototype)?;
    super::set_class(c, Class::Http2Server, server)?;
    build_secure_server(c)
}

/// `Symbol.asyncDispose` and the rejection-capture symbol, as `Http2Server.prototype` methods.
fn define_server_symbols(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let dispose =
        crate::modules::stream_shared_vm::utils::registered_symbol(c, "nodejs.asyncDispose")?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let async_dispose = get(c, symbol, "asyncDispose")?;
    let dispose = if is_undefined(c, async_dispose) {
        dispose
    } else {
        async_dispose
    };
    let disposer = closure(c, Member::AsyncDispose, &[])?;
    define_data(
        c,
        prototype,
        &[(Key::Rooted(dispose), disposer)],
        Attrs::HIDDEN,
    )?;
    let capture =
        crate::modules::stream_shared_vm::utils::registered_symbol(c, "nodejs.rejection")?;
    let rejection = closure(c, Member::CaptureRejection, &[])?;
    define_data(
        c,
        prototype,
        &[(Key::Rooted(capture), rejection)],
        Attrs::HIDDEN,
    )?;
    Ok(())
}

/// `Http2SecureServer`, over `tls.Server`.
fn build_secure_server(c: &mut Context<'_>) -> Result<(), RootedError> {
    let tls = crate::host::shared_vm::commonjs::tls_module(c)?;
    let tls_server = get(c, tls, "Server")?;
    let secure = constructor(c, Member::SecureConstruct, "Http2SecureServer")?;
    crate::modules::stream_shared_vm::inherit(c, secure, tls_server)?;
    let prototype = get(c, secure, "prototype")?;
    super::class_methods(
        c,
        prototype,
        &[
            ("setTimeout", Member::SetTimeout),
            ("updateSettings", Member::UpdateSettings),
            ("close", Member::SecureClose),
            ("closeIdleConnections", Member::CloseIdleConnections),
        ],
    )?;
    super::set_class(c, Class::Http2SecureServer, secure)?;
    let setup = closure(c, Member::SetupCompat, &[])?;
    super::set_class(c, Class::SetupCompat, setup)
}

pub(crate) use members::member;

/// `closeAllSessions(server)`: close every live session gracefully.
fn close_all_sessions(c: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    let sessions = get_slot(c, server, Slot::Sessions)?;
    let global = c.global_root()?;
    let array = get(c, global, "Array")?;
    let live = call_method(c, array, "from", &[sessions])?;
    for session in c.array_like_values_rooted(live)? {
        call_method(c, session, "close", &[])?;
    }
    Ok(())
}

fn allow_http1(c: &mut Context<'_>, server: RootId) -> Result<bool, RootedError> {
    let options = get_slot(c, server, Slot::Options)?;
    if !c.is_object_rooted(options)? {
        return Ok(false);
    }
    let allow = get(c, options, "allowHTTP1")?;
    Ok(c.rooted_value(allow).and_then(|value| value.as_bool()) == Some(true))
}

/// The construction both server classes share after their base class.
fn initialize(
    c: &mut Context<'_>,
    server: RootId,
    options: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    put_slot(c, server, Slot::Options, options)?;
    let global = c.global_root()?;
    let set = get(c, global, "Set")?;
    let sessions = c.construct_rooted(set, set, &[])?;
    put_slot(c, server, Slot::Sessions, sessions)?;
    put_number(c, server, "timeout", 0.0)?;
    let setup = class(c, Class::SetupCompat)?;
    on(c, server, "newListener", setup)?;
    if c.is_callable_rooted(listener)? {
        on(c, server, "request", listener)?;
    }
    Ok(())
}

/// `connectionListener(socket)`: `this` is the server.
fn connection(c: &mut Context<'_>, server: RootId, socket: RootId) -> Result<(), RootedError> {
    let options = get_slot(c, server, Slot::Options)?;
    let options = if c.is_object_rooted(options)? {
        options
    } else {
        c.object_rooted()?
    };
    let alpn = get(c, socket, "alpnProtocol")?;
    let http1 = c.rooted_value(alpn).and_then(|value| value.as_bool()) == Some(false)
        || c.string_text(alpn)?.as_deref() == Some(ALPN_HTTP1);
    if http1 {
        if allow_http1(c, server)? {
            crate::modules::http_shared_vm::server::connection_listener(c, server, &[socket])?;
            return Ok(());
        }
        if !emit(c, server, "unknownProtocol", &[socket])? {
            reject_unknown_protocol(c, socket, options)?;
        }
        return Ok(());
    }
    let class = class(c, Class::ServerHttp2Session)?;
    let session = c.construct_rooted(class, class, &[options, socket, server])?;
    let stream = closure(c, Member::SessionStream, &[])?;
    on(c, session, "stream", stream)?;
    let error = closure(c, Member::SessionError, &[])?;
    on(c, session, "error", error)?;
    let timeout = get(c, server, "timeout")?;
    if c.truthy_rooted(timeout)? {
        let listener = closure(c, Member::SessionTimeout, &[])?;
        call_method(c, session, "setTimeout", &[timeout, listener])?;
    }
    put_slot(c, socket, Slot::Server, server)?;
    emit(c, server, "session", &[session]).map(drop)
}

/// A socket that negotiated no HTTP/2 and that no listener takes: it is answered with the
/// 403 response, and destroyed unless it ends within `unknownProtocolTimeout`.
fn reject_unknown_protocol(
    c: &mut Context<'_>,
    socket: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let fire = closure(c, Member::UnknownProtocolTimeout, &[socket])?;
    let delay = get(c, options, "unknownProtocolTimeout")?;
    let undefined = c.undefined();
    let timer = crate::modules::timers_shared_vm::set_timeout(c, undefined, &[fire, delay])?;
    call_method(c, timer, "unref", &[])?;
    let clear = closure(c, Member::ClearUnknownProtocolTimeout, &[timer])?;
    once(c, socket, "close", clear)?;
    let response = c.string_rooted(UNKNOWN_PROTOCOL_RESPONSE);
    call_method(c, socket, "end", &[response])?;
    Ok(())
}

/// `Http2Server.prototype[EventEmitter.captureRejectionSymbol](err, event, ...args)`.
fn capture_rejection(
    c: &mut Context<'_>,
    server: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    let (error, event) = (at(0), at(1));
    match c.string_text(event)?.as_deref() {
        Some("stream") => reject_stream(c, error, at(THIRD_ARGUMENT)),
        Some("request") => reject_request(c, at(FOURTH_ARGUMENT)),
        _ => reject_via_net_server(c, server, args),
    }
}

/// A stream whose handler failed: destroyed once its headers were sent, else answered 500.
fn reject_stream(c: &mut Context<'_>, error: RootId, stream: RootId) -> Result<(), RootedError> {
    let sent = get(c, stream, "sentHeaders")?;
    if c.truthy_rooted(sent)? {
        call_method(c, stream, "destroy", &[error])?;
    } else {
        let headers = c.object_rooted()?;
        put_number(
            c,
            headers,
            super::headers::STATUS,
            STATUS_INTERNAL_SERVER_ERROR,
        )?;
        call_method(c, stream, "respond", &[headers])?;
        call_method(c, stream, "end", &[])?;
    }
    Ok(())
}

/// A request whose handler failed: the response is replaced by a 500 while nothing has
/// been sent, else destroyed.
fn reject_request(c: &mut Context<'_>, response: RootId) -> Result<(), RootedError> {
    if !truthy_member(c, response, "headersSent")? && !truthy_member(c, response, "finished")? {
        let names = call_method(c, response, "getHeaderNames", &[])?;
        for name in c.array_like_values_rooted(names)? {
            call_method(c, response, "removeHeader", &[name])?;
        }
        put_number(c, response, "statusCode", STATUS_INTERNAL_SERVER_ERROR)?;
        let codes = crate::modules::http_status_shared_vm::codes(c)?;
        let text = get(c, codes, "500")?;
        call_method(c, response, "end", &[text])?;
    } else {
        call_method(c, response, "destroy", &[])?;
    }
    Ok(())
}

/// Any other event goes to the `net.Server` rejection capture, when it has one.
fn reject_via_net_server(
    c: &mut Context<'_>,
    server: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let net = crate::host::shared_vm::commonjs::net_module(c)?;
    let net_server = get(c, net, "Server")?;
    let prototype = get(c, net_server, "prototype")?;
    let capture =
        crate::modules::stream_shared_vm::utils::registered_symbol(c, "nodejs.rejection")?;
    let base = c.get_property_rooted(prototype, capture)?;
    if c.is_callable_rooted(base)? {
        c.call_rooted(base, server, args)?;
    }
    Ok(())
}
