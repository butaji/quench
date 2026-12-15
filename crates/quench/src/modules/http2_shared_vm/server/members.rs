//! The HTTP/2 server members: dispatch from `Member` to each member's body.
use super::*;

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member = current::<Member>(c)?;
    match member {
        Member::Construct | Member::SecureConstruct => construct_member(c, this, args, member),
        Member::SetTimeout | Member::UpdateSettings | Member::SecureClose => {
            control_member(c, this, args, member)
        }
        Member::Close | Member::CloseIdleConnections | Member::AsyncDispose => {
            close_member(c, this, args, member)
        }
        Member::Disposed | Member::CaptureRejection | Member::Connection | Member::SetupCompat => {
            dispose_member(c, this, args, member)
        }
        Member::ServerStream | Member::ShouldUpgrade => event_member(c, this, args, member),
        Member::SessionStream | Member::SessionError => session_event_member(c, this, args, member),
        Member::SessionTimeout
        | Member::TlsClientError
        | Member::UnknownProtocolTimeout
        | Member::ClearUnknownProtocolTimeout => socket_member(c, this, args, member),
    }
}

/// Constructors for the server and its TLS variant.
fn construct_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::Construct => {
            let options = initialize_options(c, at(0))?;
            let net = crate::host::shared_vm::commonjs::net_module(c)?;
            let net_server = get(c, net, "Server")?;
            let connection = closure(c, Member::Connection, &[])?;
            c.call_rooted(net_server, this, &[options, connection])?;
            initialize(c, this, options, at(1))?;
            Ok(undefined)
        }
        Member::SecureConstruct => {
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
        Member::SetTimeout
        | Member::UpdateSettings
        | Member::SecureClose
        | Member::Close
        | Member::CloseIdleConnections
        | Member::AsyncDispose
        | Member::Disposed
        | Member::CaptureRejection
        | Member::Connection
        | Member::SetupCompat
        | Member::ServerStream
        | Member::SessionStream
        | Member::SessionError
        | Member::SessionTimeout
        | Member::TlsClientError
        | Member::UnknownProtocolTimeout
        | Member::ClearUnknownProtocolTimeout
        | Member::ShouldUpgrade => unreachable!("only the construct_member members route to construct_member"),
    }
}

/// Timeouts, settings and the secure and plain close paths.
fn control_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::SetTimeout => {
            let (msecs, callback) = (at(0), at(1));
            put(c, this, "timeout", msecs)?;
            if !is_undefined(c, callback) {
                super::super::validate_function(c, callback, "callback")?;
                on(c, this, "timeout", callback)?;
            }
            Ok(this)
        }
        Member::UpdateSettings => {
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
        Member::SecureClose => {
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
        Member::Construct
        | Member::SecureConstruct
        | Member::Close
        | Member::CloseIdleConnections
        | Member::AsyncDispose
        | Member::Disposed
        | Member::CaptureRejection
        | Member::Connection
        | Member::SetupCompat
        | Member::ServerStream
        | Member::SessionStream
        | Member::SessionError
        | Member::SessionTimeout
        | Member::TlsClientError
        | Member::UnknownProtocolTimeout
        | Member::ClearUnknownProtocolTimeout
        | Member::ShouldUpgrade => unreachable!("only the control_member members route to control_member"),
    }
}

/// Plain close, idle-connection closing and async disposal.
fn close_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    let undefined = c.undefined();
    match member {
        Member::Close => {
            let net = crate::host::shared_vm::commonjs::net_module(c)?;
            let net_server = get(c, net, "Server")?;
            let prototype = get(c, net_server, "prototype")?;
            let close = get(c, prototype, "close")?;
            let result = c.call_rooted(close, this, args)?;
            close_all_sessions(c, this)?;
            Ok(result)
        }
        Member::CloseIdleConnections => {
            if allow_http1(c, this)? {
                let http = crate::modules::http_shared_vm::module(c)?;
                let server = get(c, http, "Server")?;
                let prototype = get(c, server, "prototype")?;
                let close = get(c, prototype, "closeIdleConnections")?;
                c.call_rooted(close, this, args)?;
            }
            Ok(undefined)
        }
        Member::AsyncDispose => {
            let promise = c.pending_promise_rooted()?;
            let done = closure(c, Member::Disposed, &[promise])?;
            let net = crate::host::shared_vm::commonjs::net_module(c)?;
            let net_server = get(c, net, "Server")?;
            let prototype = get(c, net_server, "prototype")?;
            let close = get(c, prototype, "close")?;
            c.call_rooted(close, this, &[done])?;
            Ok(promise)
        }
        Member::Construct
        | Member::SecureConstruct
        | Member::SetTimeout
        | Member::UpdateSettings
        | Member::SecureClose
        | Member::Disposed
        | Member::CaptureRejection
        | Member::Connection
        | Member::SetupCompat
        | Member::ServerStream
        | Member::SessionStream
        | Member::SessionError
        | Member::SessionTimeout
        | Member::TlsClientError
        | Member::UnknownProtocolTimeout
        | Member::ClearUnknownProtocolTimeout
        | Member::ShouldUpgrade => unreachable!("only the close_member members route to close_member"),
    }
}

/// Disposal completion, rejection capture and compatibility setup.
fn dispose_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::Disposed => {
            let [promise] = captured(c)?;
            let error = at(0);
            if c.truthy_rooted(error)? {
                c.reject_promise_rooted(promise, error)?;
            } else {
                c.resolve_promise_rooted(promise, undefined)?;
            }
            Ok(undefined)
        }
        Member::CaptureRejection => {
            capture_rejection(c, this, args)?;
            Ok(undefined)
        }
        Member::Connection => {
            connection(c, this, at(0))?;
            Ok(undefined)
        }
        Member::SetupCompat => {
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
        Member::Construct
        | Member::SecureConstruct
        | Member::SetTimeout
        | Member::UpdateSettings
        | Member::SecureClose
        | Member::Close
        | Member::CloseIdleConnections
        | Member::AsyncDispose
        | Member::ServerStream
        | Member::SessionStream
        | Member::SessionError
        | Member::SessionTimeout
        | Member::TlsClientError
        | Member::UnknownProtocolTimeout
        | Member::ClearUnknownProtocolTimeout
        | Member::ShouldUpgrade => unreachable!("only the dispose_member members route to dispose_member"),
    }
}

const SERVER_STREAM_RAW_ARGUMENT: usize = 3;

/// Server stream events and the upgrade listener count.
/// Server stream events and the upgrade listener count.
fn event_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::ServerStream => {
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
        Member::ShouldUpgrade => {
            let count = crate::modules::stream_shared_vm::listener_count(c, this, "upgrade")?;
            Ok(c.boolean(count > 0.0))
        }
        Member::Construct
        | Member::SecureConstruct
        | Member::SetTimeout
        | Member::UpdateSettings
        | Member::SecureClose
        | Member::Close
        | Member::CloseIdleConnections
        | Member::AsyncDispose
        | Member::Disposed
        | Member::CaptureRejection
        | Member::Connection
        | Member::SetupCompat
        | Member::SessionStream
        | Member::SessionError
        | Member::SessionTimeout
        | Member::TlsClientError
        | Member::UnknownProtocolTimeout
        | Member::ClearUnknownProtocolTimeout => unreachable!("only the event_member members route to event_member"),
    }
}

/// Session stream and error events, forwarded to the server.
fn session_event_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::SessionStream => {
            let server = get_slot(c, this, Slot::Server)?;
            if !is_undefined(c, server) {
                let event = c.string_rooted("stream");
                let mut values = vec![event];
                values.extend_from_slice(args);
                call_method(c, server, "emit", &values)?;
            }
            Ok(undefined)
        }
        Member::SessionError => {
            let server = get_slot(c, this, Slot::Server)?;
            if !is_undefined(c, server) {
                emit(c, server, "sessionError", &[at(0), this])?;
            }
            Ok(undefined)
        }
        Member::Construct
        | Member::SecureConstruct
        | Member::SetTimeout
        | Member::UpdateSettings
        | Member::SecureClose
        | Member::Close
        | Member::CloseIdleConnections
        | Member::AsyncDispose
        | Member::Disposed
        | Member::CaptureRejection
        | Member::Connection
        | Member::SetupCompat
        | Member::ServerStream
        | Member::SessionTimeout
        | Member::TlsClientError
        | Member::UnknownProtocolTimeout
        | Member::ClearUnknownProtocolTimeout
        | Member::ShouldUpgrade => unreachable!("only the session_event_member members route to session_event_member"),
    }
}

/// Session timeouts, TLS client errors and unknown-protocol timers.
fn socket_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        Member::SessionTimeout => {
            if truthy_member(c, this, "destroyed")? || truthy_member(c, this, "closed")? {
                return Ok(undefined);
            }
            let server = get_slot(c, this, Slot::Server)?;
            if !emit(c, server, "timeout", &[this])? {
                call_method(c, this, "destroy", &[])?;
            }
            Ok(undefined)
        }
        Member::TlsClientError => {
            let (error, socket) = (at(0), at(1));
            if !emit(c, this, "clientError", &[error, socket])? {
                call_method(c, socket, "destroy", &[error])?;
            }
            Ok(undefined)
        }
        Member::UnknownProtocolTimeout => {
            let [socket] = captured(c)?;
            if !truthy_member(c, socket, "destroyed")? {
                call_method(c, socket, "destroy", &[])?;
            }
            Ok(undefined)
        }
        Member::ClearUnknownProtocolTimeout => {
            let [timer] = captured(c)?;
            crate::modules::timers_shared_vm::clear_timer(c, undefined, &[timer])?;
            Ok(undefined)
        }
        Member::Construct
        | Member::SecureConstruct
        | Member::SetTimeout
        | Member::UpdateSettings
        | Member::SecureClose
        | Member::Close
        | Member::CloseIdleConnections
        | Member::AsyncDispose
        | Member::Disposed
        | Member::CaptureRejection
        | Member::Connection
        | Member::SetupCompat
        | Member::ServerStream
        | Member::SessionStream
        | Member::SessionError
        | Member::ShouldUpgrade => unreachable!("only the socket_member members route to socket_member"),
    }
}
