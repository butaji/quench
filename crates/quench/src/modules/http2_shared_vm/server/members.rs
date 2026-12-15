//! The HTTP/2 server members: dispatch from `Member` to each member's body.
use super::*;
use crate::modules::host_member_groups::member_groups;

member_groups! {
    enum ServerGroup for Member {
        Construct(ConstructMember) => [Construct, SecureConstruct],
        Control(ControlMember) => [SetTimeout, UpdateSettings, SecureClose],
        Close(CloseMember) => [Close, CloseIdleConnections, AsyncDispose],
        Dispose(DisposeMember) => [Disposed, CaptureRejection, Connection, SetupCompat],
        Event(EventMember) => [ServerStream, ShouldUpgrade],
        SessionEvent(SessionEventMember) => [SessionStream, SessionError],
        Socket(SocketMember) => [SessionTimeout, TlsClientError, UnknownProtocolTimeout, ClearUnknownProtocolTimeout],
    }
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match ServerGroup::of(current::<Member>(c)?) {
        ServerGroup::Construct(member) => construct_member(c, this, args, member),
        ServerGroup::Control(member) => control_member(c, this, args, member),
        ServerGroup::Close(member) => close_member(c, this, args, member),
        ServerGroup::Dispose(member) => dispose_member(c, this, args, member),
        ServerGroup::Event(member) => event_member(c, this, args, member),
        ServerGroup::SessionEvent(member) => session_event_member(c, this, args, member),
        ServerGroup::Socket(member) => socket_member(c, this, args, member),
    }
}

/// Constructors for the server and its TLS variant.
fn construct_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: ConstructMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        ConstructMember::Construct => {
            let options = initialize_options(c, at(0))?;
            let net = crate::host::shared_vm::commonjs::net_module(c)?;
            let net_server = get(c, net, "Server")?;
            let connection = closure(c, Member::Connection, &[])?;
            c.call_rooted(net_server, this, &[options, connection])?;
            initialize(c, this, options, at(1))?;
            Ok(undefined)
        }
        ConstructMember::SecureConstruct => {
            let options = tls_options(c, at(0), None)?;
            let tls = crate::host::shared_vm::commonjs::tls_module(c)?;
            let tls_server = get(c, tls, "Server")?;
            let connection = closure(c, Member::Connection, &[])?;
            c.call_rooted(tls_server, this, &[options, connection])?;
            initialize(c, this, options, at(1))?;
            if allow_http1(c, this)? {
                let http_options = super::super::spread(c, options)?;
                let http1 = get(c, options, "http1Options")?;
                super::super::assign(c, http_options, http1)?;
                crate::modules::http_shared_vm::server::store_options(c, this, http_options)?;
                let should_upgrade = closure(c, Member::ShouldUpgrade, &[])?;
                put(c, this, "shouldUpgradeCallback", should_upgrade)?;
            }
            let client_error = closure(c, Member::TlsClientError, &[])?;
            on(c, this, "tlsClientError", client_error)?;
            Ok(undefined)
        }
    }
}

/// Timeouts, settings and the secure and plain close paths.
fn control_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: ControlMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        ControlMember::SetTimeout => {
            let (msecs, callback) = (at(0), at(1));
            put(c, this, "timeout", msecs)?;
            if !is_undefined(c, callback) {
                super::super::validate_function(c, callback, "callback")?;
                on(c, this, "timeout", callback)?;
            }
            Ok(this)
        }
        ControlMember::UpdateSettings => {
            let settings = at(0);
            super::super::assert_is_object(c, settings, "settings", "Object")?;
            super::super::settings::validate(c, settings)?;
            let options = get_slot(c, this, Slot::Options)?;
            let current = get(c, options, "settings")?;
            let merged = super::super::spread(c, current)?;
            super::super::assign(c, merged, settings)?;
            put(c, options, "settings", merged)?;
            Ok(undefined)
        }
        ControlMember::SecureClose => {
            if allow_http1(c, this)? {
                crate::modules::http_shared_vm::server::pre_close(c, this)?;
            }
            let tls = crate::host::shared_vm::commonjs::tls_module(c)?;
            let tls_server = get(c, tls, "Server")?;
            let prototype = get(c, tls_server, "prototype")?;
            let close = get(c, prototype, "close")?;
            let result = c.call_rooted(close, this, args)?;
            close_all_sessions(c, this)?;
            Ok(result)
        }
    }
}

/// Plain close, idle-connection closing and async disposal.
fn close_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: CloseMember) -> Outcome {
    let undefined = c.undefined();
    match member {
        CloseMember::Close => {
            let net = crate::host::shared_vm::commonjs::net_module(c)?;
            let net_server = get(c, net, "Server")?;
            let prototype = get(c, net_server, "prototype")?;
            let close = get(c, prototype, "close")?;
            let result = c.call_rooted(close, this, args)?;
            close_all_sessions(c, this)?;
            Ok(result)
        }
        CloseMember::CloseIdleConnections => {
            if allow_http1(c, this)? {
                let http = crate::modules::http_shared_vm::module(c)?;
                let server = get(c, http, "Server")?;
                let prototype = get(c, server, "prototype")?;
                let close = get(c, prototype, "closeIdleConnections")?;
                c.call_rooted(close, this, args)?;
            }
            Ok(undefined)
        }
        CloseMember::AsyncDispose => {
            let promise = c.pending_promise_rooted()?;
            let done = closure(c, Member::Disposed, &[promise])?;
            let net = crate::host::shared_vm::commonjs::net_module(c)?;
            let net_server = get(c, net, "Server")?;
            let prototype = get(c, net_server, "prototype")?;
            let close = get(c, prototype, "close")?;
            c.call_rooted(close, this, &[done])?;
            Ok(promise)
        }
    }
}

/// Disposal completion, rejection capture and compatibility setup.
fn dispose_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: DisposeMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        DisposeMember::Disposed => {
            let [promise] = captured(c)?;
            let error = at(0);
            if c.truthy_rooted(error)? {
                c.reject_promise_rooted(promise, error)?;
            } else {
                c.resolve_promise_rooted(promise, undefined)?;
            }
            Ok(undefined)
        }
        DisposeMember::CaptureRejection => {
            capture_rejection(c, this, args)?;
            Ok(undefined)
        }
        DisposeMember::Connection => {
            connection(c, this, at(0))?;
            Ok(undefined)
        }
        DisposeMember::SetupCompat => {
            if c.string_text(at(0))?.as_deref() == Some("request") {
                let setup = class(c, Class::SetupCompat)?;
                remove_listener(c, this, "newListener", setup)?;
                let options = get_slot(c, this, Slot::Options)?;
                let request = get(c, options, "Http2ServerRequest")?;
                let response = get(c, options, "Http2ServerResponse")?;
                let listener = closure(c, Member::ServerStream, &[this, request, response])?;
                on(c, this, "stream", listener)?;
            }
            Ok(undefined)
        }
    }
}

const SERVER_STREAM_RAW_ARGUMENT: usize = 3;

/// Server stream events and the upgrade listener count.
/// Server stream events and the upgrade listener count.
fn event_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: EventMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        EventMember::ServerStream => {
            let [server, request, response] = captured(c)?;
            super::super::compat::on_server_stream(
                c,
                server,
                request,
                response,
                at(0),
                at(1),
                at(SERVER_STREAM_RAW_ARGUMENT),
            )?;
            Ok(undefined)
        }
        EventMember::ShouldUpgrade => {
            let count = crate::modules::stream_shared_vm::listener_count(c, this, "upgrade")?;
            Ok(c.boolean(count > 0.0))
        }
    }
}

/// Session stream and error events, forwarded to the server.
fn session_event_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: SessionEventMember,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        SessionEventMember::SessionStream => {
            let server = get_slot(c, this, Slot::Server)?;
            if !is_undefined(c, server) {
                let event = c.string_rooted("stream");
                let mut values = vec![event];
                values.extend_from_slice(args);
                call_method(c, server, "emit", &values)?;
            }
            Ok(undefined)
        }
        SessionEventMember::SessionError => {
            let server = get_slot(c, this, Slot::Server)?;
            if !is_undefined(c, server) {
                emit(c, server, "sessionError", &[at(0), this])?;
            }
            Ok(undefined)
        }
    }
}

/// Session timeouts, TLS client errors and unknown-protocol timers.
fn socket_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: SocketMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        SocketMember::SessionTimeout => {
            if truthy_member(c, this, "destroyed")? || truthy_member(c, this, "closed")? {
                return Ok(undefined);
            }
            let server = get_slot(c, this, Slot::Server)?;
            if !emit(c, server, "timeout", &[this])? {
                call_method(c, this, "destroy", &[])?;
            }
            Ok(undefined)
        }
        SocketMember::TlsClientError => {
            let (error, socket) = (at(0), at(1));
            if !emit(c, this, "clientError", &[error, socket])? {
                call_method(c, socket, "destroy", &[error])?;
            }
            Ok(undefined)
        }
        SocketMember::UnknownProtocolTimeout => {
            let [socket] = captured(c)?;
            if !truthy_member(c, socket, "destroyed")? {
                call_method(c, socket, "destroy", &[])?;
            }
            Ok(undefined)
        }
        SocketMember::ClearUnknownProtocolTimeout => {
            let [timer] = captured(c)?;
            crate::modules::timers_shared_vm::clear_timer(c, undefined, &[timer])?;
            Ok(undefined)
        }
    }
}
