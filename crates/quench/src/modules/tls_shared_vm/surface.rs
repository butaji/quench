//! The public `tls` surface (lib/tls.js, lib/_tls_wrap.js, lib/_tls_common.js): the
//! `SecureContext` facades, `TLSSocket` and `Server` over the native session operations,
//! and the module functions.

use crate::modules::host_members::{accessors, constructor, current, function, members};
use crate::modules::js::{
    Context, FOURTH_ARGUMENT, Outcome, THIRD_ARGUMENT, call_method, get, is_nullish, node_state,
    set,
};
use quench_runtime::{RootId, RootedError};

#[path = "surface/alpn.rs"]
mod alpn;
#[path = "surface/arms.rs"]
mod arms;
#[path = "surface/exports.rs"]
mod exports;
use alpn::convert_alpn_protocols;
use arms::{
    add_context, connect_end, connect_error, construct_server, construct_socket, destroy_soon,
    handle_timeout, keylog_new_listener, server_rejection, server_socket_keylog,
    set_default_ca_certificates, ticket_keys,
};
use exports::{
    export_classes, export_functions, export_keylog_listeners, server_class, socket_class,
};

members!(
    Surface,
    "tlsSurface",
    [
        NativeSecureContext,
        NativeExternal,
        SecureContext,
        CreateSecureContext,
        TlsSocket,
        Server,
        CreateServer,
        Connect,
        GetCiphers,
        ConvertAlpnProtocols,
        GetCaCertificates,
        SetDefaultCaCertificates,
        CheckServerIdentity,
        GetProtocol,
        GetPeerCertificate,
        GetCertificate,
        GetPeerX509Certificate,
        GetX509Certificate,
        GetCipher,
        GetSession,
        GetTlsTicket,
        IsSessionReused,
        DestroySoon,
        Start,
        TlsError,
        /// `_emitTLSError(err)`: the error `_tlsError` releases, as an `error` event.
        EmitTlsError,
        /// `_handleTimeout()`: the handshake deadline passed.
        HandleTimeout,
        /// `keylogNewListener(event)`: the first `keylog` listener turns on the session's key
        /// log; `onSocketKeylog(line)` forwards a server socket's lines to its server.
        KeylogNewListener,
        ServerSocketKeylog,
        ReleaseControl,
        ServerRejection,
        SetSecureContext,
        SetTicketKeys,
        GetTicketKeys,
        AddContext,
        /// `tls.connect`'s `onConnectEnd` and its reset-error projection, on the socket.
        ConnectEnd,
        ConnectError,
    ]
);

/// Node's renegotiation limits (`CLIENT_RENEG_LIMIT`, `CLIENT_RENEG_WINDOW` seconds).
const CLIENT_RENEG_LIMIT: f64 = 3.0;
const CLIENT_RENEG_WINDOW: f64 = 600.0;
/// The certificate stores `getCACertificates` names.
const BUNDLED_STORE: &str = "bundled";
const DEFAULT_STORE: &str = "default";

/// The context facades (`NativeSecureContext`, `SecureContext`, `createSecureContext`).
pub(crate) fn context_facades(c: &mut Context<'_>) -> Outcome {
    let native = constructor(c, Surface::NativeSecureContext, "SecureContext")?;
    let prototype = get(c, native, "prototype")?;
    accessors(
        c,
        prototype,
        &[("_external", Surface::NativeExternal, None)],
    )?;
    let secure_context = constructor(c, Surface::SecureContext, "SecureContext")?;
    let create = function(c, Surface::CreateSecureContext, "createSecureContext", &[])?;
    let api = c.object_rooted()?;
    set(c, api, "NativeSecureContext", native)?;
    set(c, api, "SecureContext", secure_context)?;
    set(c, api, "createSecureContext", create)?;
    let cache = c.null_object_rooted()?;
    set(c, api, "caCertificates", cache)?;
    Ok(api)
}

/// The `tls` module: its constants and functions, `TLSSocket` and `Server`.
pub(crate) fn build(
    c: &mut Context<'_>,
    api: RootId,
    net: RootId,
    defaults: &[(&str, String)],
) -> Outcome {
    let socket = socket_class(c, net)?;
    let server = server_class(c, net)?;
    let module = c.object_rooted()?;
    let limit = c.number(CLIENT_RENEG_LIMIT);
    set(c, module, "CLIENT_RENEG_LIMIT", limit)?;
    let window = c.number(CLIENT_RENEG_WINDOW);
    set(c, module, "CLIENT_RENEG_WINDOW", window)?;
    for (name, value) in defaults {
        let value = c.string_rooted(value);
        set(c, module, name, value)?;
    }
    export_functions(c, module)?;
    export_classes(c, api, module, socket, server)?;
    export_keylog_listeners(c, api)?;
    Ok(module)
}

/// The facade fields holding the shared key log listeners.
pub(crate) const KEYLOG_NEW_LISTENER: &str = "keylogNewListener";
pub(crate) const SERVER_SOCKET_KEYLOG: &str = "onSocketKeylog";

fn inherit(c: &mut Context<'_>, class: RootId, net: RootId, base: &str) -> Result<(), RootedError> {
    let base = get(c, net, base)?;
    crate::modules::stream_shared_vm::inherit(c, class, base).map(drop)
}

/// The members each dispatch group answers, one table per domain.
const CONTEXT_MEMBERS: &[Surface] = &[
    Surface::NativeSecureContext,
    Surface::NativeExternal,
    Surface::SecureContext,
    Surface::CreateSecureContext,
    Surface::CreateServer,
    Surface::Server,
];
const SERVER_MEMBERS: &[Surface] = &[
    Surface::SetSecureContext,
    Surface::ServerRejection,
    Surface::ServerSocketKeylog,
    Surface::KeylogNewListener,
    Surface::SetTicketKeys,
    Surface::GetTicketKeys,
    Surface::AddContext,
    Surface::HandleTimeout,
];
const MODULE_MEMBERS: &[Surface] = &[
    Surface::GetCiphers,
    Surface::ConvertAlpnProtocols,
    Surface::GetCaCertificates,
    Surface::SetDefaultCaCertificates,
    Surface::CheckServerIdentity,
    Surface::GetPeerX509Certificate,
    Surface::GetX509Certificate,
];
const INFO_MEMBERS: &[Surface] = &[
    Surface::GetProtocol,
    Surface::GetPeerCertificate,
    Surface::GetCertificate,
    Surface::GetCipher,
    Surface::GetSession,
    Surface::GetTlsTicket,
    Surface::IsSessionReused,
];
const SOCKET_MEMBERS: &[Surface] = &[
    Surface::TlsSocket,
    Surface::Connect,
    Surface::Start,
    Surface::TlsError,
    Surface::EmitTlsError,
    Surface::ReleaseControl,
];

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let surface = current::<Surface>(c)?;
    if CONTEXT_MEMBERS.contains(&surface) {
        return context_member(c, this, args, surface);
    }
    if SERVER_MEMBERS.contains(&surface) {
        return server_member(c, this, args, surface);
    }
    if MODULE_MEMBERS.contains(&surface) {
        return module_member(c, this, args, surface);
    }
    if INFO_MEMBERS.contains(&surface) {
        return info_member(c, this, args, surface);
    }
    if SOCKET_MEMBERS.contains(&surface) {
        return socket_member(c, this, args, surface);
    }
    connection_member(c, this, args, surface)
}

/// The context facades and the constructors that build a secure context or a server.
fn context_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: Surface) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        Surface::NativeSecureContext => super::contexts::register(c, undefined, &[this]),
        Surface::NativeExternal => {
            let error = c.type_error_rooted("Illegal invocation")?;
            Err(c.throw(error))
        }
        Surface::SecureContext => {
            let class = get_api(c, "SecureContext")?;
            let existing = c.is_object_rooted(this)? && c.instance_of_rooted(this, class)?;
            let existing = c.boolean(existing);
            super::facade::initialize(
                c,
                undefined,
                &[
                    this,
                    existing,
                    at(0),
                    at(1),
                    at(THIRD_ARGUMENT),
                    at(FOURTH_ARGUMENT),
                ],
            )
        }
        Surface::CreateSecureContext => super::facade::create(c, undefined, &[at(0)]),
        Surface::CreateServer => super::server::create(c, undefined, &[at(0), at(1)]),
        Surface::Server => construct_server(c, this, args),
        Surface::TlsSocket
        | Surface::Connect
        | Surface::GetCiphers
        | Surface::ConvertAlpnProtocols
        | Surface::GetCaCertificates
        | Surface::SetDefaultCaCertificates
        | Surface::CheckServerIdentity
        | Surface::GetProtocol
        | Surface::GetPeerCertificate
        | Surface::GetCertificate
        | Surface::GetPeerX509Certificate
        | Surface::GetX509Certificate
        | Surface::GetCipher
        | Surface::GetSession
        | Surface::GetTlsTicket
        | Surface::IsSessionReused
        | Surface::DestroySoon
        | Surface::Start
        | Surface::TlsError
        | Surface::EmitTlsError
        | Surface::HandleTimeout
        | Surface::KeylogNewListener
        | Surface::ServerSocketKeylog
        | Surface::ReleaseControl
        | Surface::ServerRejection
        | Surface::SetSecureContext
        | Surface::SetTicketKeys
        | Surface::GetTicketKeys
        | Surface::AddContext
        | Surface::ConnectEnd
        | Surface::ConnectError => unreachable!("routed to a context member"),
    }
}

/// The server's keylog, ticket, context registry and handshake-timeout members.
fn server_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: Surface) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        Surface::SetSecureContext => super::server::set_context(c, this, &[at(0)]),
        Surface::ServerRejection => server_rejection(c, this, args),
        Surface::ServerSocketKeylog => server_socket_keylog(c, this, args),
        Surface::KeylogNewListener => keylog_new_listener(c, this, args),
        Surface::SetTicketKeys | Surface::GetTicketKeys => ticket_keys(c, this, args, surface),
        Surface::AddContext => add_context(c, this, args),
        Surface::HandleTimeout => handle_timeout(c, this),
        Surface::NativeSecureContext
        | Surface::NativeExternal
        | Surface::SecureContext
        | Surface::CreateSecureContext
        | Surface::TlsSocket
        | Surface::Server
        | Surface::CreateServer
        | Surface::Connect
        | Surface::GetCiphers
        | Surface::ConvertAlpnProtocols
        | Surface::GetCaCertificates
        | Surface::SetDefaultCaCertificates
        | Surface::CheckServerIdentity
        | Surface::GetProtocol
        | Surface::GetPeerCertificate
        | Surface::GetCertificate
        | Surface::GetPeerX509Certificate
        | Surface::GetX509Certificate
        | Surface::GetCipher
        | Surface::GetSession
        | Surface::GetTlsTicket
        | Surface::IsSessionReused
        | Surface::DestroySoon
        | Surface::Start
        | Surface::TlsError
        | Surface::EmitTlsError
        | Surface::ReleaseControl
        | Surface::ConnectEnd
        | Surface::ConnectError => unreachable!("routed to a server member"),
    }
}

/// The module functions and the certificate projections they share with sockets.
fn module_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: Surface) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        Surface::GetCiphers => super::discovery::ciphers(c, undefined, &[]),
        Surface::ConvertAlpnProtocols => {
            convert_alpn_protocols(c, at(0), at(1))?;
            Ok(undefined)
        }
        Surface::GetCaCertificates => ca_certificates(c, at(0)),
        Surface::SetDefaultCaCertificates => set_default_ca_certificates(c, at(0)),
        Surface::CheckServerIdentity => {
            super::identity::check_server_identity(c, undefined, &[at(0), at(1)])
        }
        Surface::GetPeerX509Certificate => {
            let yes = c.boolean(true);
            let certificate = call_method(c, this, "getPeerCertificate", &[yes])?;
            x509(c, certificate)
        }
        Surface::GetX509Certificate => {
            let certificate = call_method(c, this, "getCertificate", &[])?;
            x509(c, certificate)
        }
        Surface::NativeSecureContext
        | Surface::NativeExternal
        | Surface::SecureContext
        | Surface::CreateSecureContext
        | Surface::TlsSocket
        | Surface::Server
        | Surface::CreateServer
        | Surface::Connect
        | Surface::GetProtocol
        | Surface::GetPeerCertificate
        | Surface::GetCertificate
        | Surface::GetCipher
        | Surface::GetSession
        | Surface::GetTlsTicket
        | Surface::IsSessionReused
        | Surface::DestroySoon
        | Surface::Start
        | Surface::TlsError
        | Surface::EmitTlsError
        | Surface::HandleTimeout
        | Surface::KeylogNewListener
        | Surface::ServerSocketKeylog
        | Surface::ReleaseControl
        | Surface::ServerRejection
        | Surface::SetSecureContext
        | Surface::SetTicketKeys
        | Surface::GetTicketKeys
        | Surface::AddContext
        | Surface::ConnectEnd
        | Surface::ConnectError => unreachable!("routed to a module member"),
    }
}

/// The session queries a TLSSocket answers.
fn info_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: Surface) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        Surface::GetProtocol => info(c, this, "protocol", &[]),
        Surface::GetPeerCertificate => info(c, this, "peerCertificate", &[at(0)]),
        Surface::GetCertificate => info(c, this, "certificate", &[]),
        Surface::GetCipher => info(c, this, "cipher", &[]),
        Surface::GetSession => info(c, this, "session", &[]),
        Surface::GetTlsTicket => info(c, this, "ticket", &[]),
        Surface::IsSessionReused => info(c, this, "sessionReused", &[]),
        Surface::NativeSecureContext
        | Surface::NativeExternal
        | Surface::SecureContext
        | Surface::CreateSecureContext
        | Surface::TlsSocket
        | Surface::Server
        | Surface::CreateServer
        | Surface::Connect
        | Surface::GetCiphers
        | Surface::ConvertAlpnProtocols
        | Surface::GetCaCertificates
        | Surface::SetDefaultCaCertificates
        | Surface::CheckServerIdentity
        | Surface::GetPeerX509Certificate
        | Surface::GetX509Certificate
        | Surface::DestroySoon
        | Surface::Start
        | Surface::TlsError
        | Surface::EmitTlsError
        | Surface::HandleTimeout
        | Surface::KeylogNewListener
        | Surface::ServerSocketKeylog
        | Surface::ReleaseControl
        | Surface::ServerRejection
        | Surface::SetSecureContext
        | Surface::SetTicketKeys
        | Surface::GetTicketKeys
        | Surface::AddContext
        | Surface::ConnectEnd
        | Surface::ConnectError => unreachable!("routed to an info member"),
    }
}

/// Construction and the connect and control operations of a TLSSocket.
fn socket_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: Surface) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        Surface::TlsSocket => construct_socket(c, this, args),
        Surface::Connect => connect(c, args),
        Surface::Start => super::socket::start(c, undefined, &[this]),
        Surface::TlsError => super::socket::tls_error(c, undefined, &[this, at(0)]),
        Surface::EmitTlsError => {
            emit_tls_error(c, this, at(0))?;
            Ok(undefined)
        }
        Surface::ReleaseControl => super::socket::release_control(c, undefined, &[this]),
        Surface::NativeSecureContext
        | Surface::NativeExternal
        | Surface::SecureContext
        | Surface::CreateSecureContext
        | Surface::Server
        | Surface::CreateServer
        | Surface::GetCiphers
        | Surface::ConvertAlpnProtocols
        | Surface::GetCaCertificates
        | Surface::SetDefaultCaCertificates
        | Surface::CheckServerIdentity
        | Surface::GetProtocol
        | Surface::GetPeerCertificate
        | Surface::GetCertificate
        | Surface::GetPeerX509Certificate
        | Surface::GetX509Certificate
        | Surface::GetCipher
        | Surface::GetSession
        | Surface::GetTlsTicket
        | Surface::IsSessionReused
        | Surface::DestroySoon
        | Surface::HandleTimeout
        | Surface::KeylogNewListener
        | Surface::ServerSocketKeylog
        | Surface::ServerRejection
        | Surface::SetSecureContext
        | Surface::SetTicketKeys
        | Surface::GetTicketKeys
        | Surface::AddContext
        | Surface::ConnectEnd
        | Surface::ConnectError => unreachable!("routed to a socket member"),
    }
}

/// The connection-end handlers that a TLSSocket's connect path installs.
fn connection_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    surface: Surface,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        Surface::DestroySoon => destroy_soon(c, this),
        Surface::ConnectEnd => connect_end(c, this),
        Surface::ConnectError => connect_error(c, this, at(0)),
        Surface::NativeSecureContext
        | Surface::NativeExternal
        | Surface::SecureContext
        | Surface::CreateSecureContext
        | Surface::TlsSocket
        | Surface::Server
        | Surface::CreateServer
        | Surface::Connect
        | Surface::GetCiphers
        | Surface::ConvertAlpnProtocols
        | Surface::GetCaCertificates
        | Surface::SetDefaultCaCertificates
        | Surface::CheckServerIdentity
        | Surface::GetProtocol
        | Surface::GetPeerCertificate
        | Surface::GetCertificate
        | Surface::GetPeerX509Certificate
        | Surface::GetX509Certificate
        | Surface::GetCipher
        | Surface::GetSession
        | Surface::GetTlsTicket
        | Surface::IsSessionReused
        | Surface::Start
        | Surface::TlsError
        | Surface::EmitTlsError
        | Surface::HandleTimeout
        | Surface::KeylogNewListener
        | Surface::ServerSocketKeylog
        | Surface::ReleaseControl
        | Surface::ServerRejection
        | Surface::SetSecureContext
        | Surface::SetTicketKeys
        | Surface::GetTicketKeys
        | Surface::AddContext => unreachable!("routed to a connection member"),
    }
}

fn truthy(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    c.truthy_rooted(value)
}

fn get_api(c: &mut Context<'_>, name: &str) -> Outcome {
    let api = super::facade::install(c)?;
    get(c, api, name)
}

fn info(c: &mut Context<'_>, socket: RootId, name: &str, rest: &[RootId]) -> Outcome {
    let name = c.string_rooted(name);
    let detailed = rest.first().copied().unwrap_or_else(|| c.undefined());
    let undefined = c.undefined();
    super::socket::info(c, undefined, &[socket, name, detailed])
}

/// The endpoint of a failed `tls.connect` on its error (`onConnectEnd`).
fn connect_fields(c: &mut Context<'_>, socket: RootId, error: RootId) -> Result<(), RootedError> {
    let options = get(c, socket, "_tlsOptions")?;
    for name in ["path", "host", "port", "localAddress"] {
        let value = get(c, options, name)?;
        set(c, error, name, value)?;
    }
    Ok(())
}

fn connect(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let socket = super::socket::connect(c, undefined, args)?;
    for (event, member, name) in [
        ("end", Surface::ConnectEnd, "onConnectEnd"),
        ("error", Surface::ConnectError, "onConnectError"),
    ] {
        let listener = function(c, member, name, &[])?;
        let event = c.string_rooted(event);
        call_method(c, socket, "prependListener", &[event, listener])?;
    }
    Ok(socket)
}

/// `_emitTLSError(err)`: `_tlsError` tells the owner; the socket's `error` listeners hear
/// the error only once the socket has released control.
fn emit_tls_error(c: &mut Context<'_>, socket: RootId, error: RootId) -> Result<(), RootedError> {
    let released = call_method(c, socket, "_tlsError", &[error])?;
    if c.truthy_rooted(released)? {
        let event = c.string_rooted("error");
        call_method(c, socket, "emit", &[event, released])?;
    }
    Ok(())
}

/// `toX509Certificate(certificate)`: the legacy certificate object as an
/// `X509Certificate`, with its issuer chain.
fn x509(c: &mut Context<'_>, certificate: RootId) -> Outcome {
    if !c.truthy_rooted(certificate)? {
        return Ok(c.undefined());
    }
    let raw = get(c, certificate, "raw")?;
    if !c.truthy_rooted(raw)? {
        return Ok(c.undefined());
    }
    let crypto = crate::host::shared_vm::commonjs::crypto_module(c)?;
    let class = get(c, crypto, "X509Certificate")?;
    let result = c.construct_rooted(class, class, &[raw])?;
    let issuer = get(c, certificate, "issuerCertificate")?;
    if c.truthy_rooted(issuer)? && !c.strict_equal_rooted(issuer, certificate)? {
        let issuer = x509(c, issuer)?;
        crate::modules::crypto_node::x509::set_issuer(c, result, issuer)?;
    }
    Ok(result)
}

/// `tls.getCACertificates(type)`, cached per store.
fn ca_certificates(c: &mut Context<'_>, kind: RootId) -> Outcome {
    let kind = if c
        .rooted_value(kind)
        .is_some_and(|value| value.is_undefined())
    {
        c.string_rooted(DEFAULT_STORE)
    } else {
        kind
    };
    if c.string_text(kind)?.as_deref() == Some(BUNDLED_STORE) {
        let module = get_api(c, "module")?;
        return get(c, module, "rootCertificates");
    }
    let cache = get_api(c, "caCertificates")?;
    let cached = if let Some(name) = c.string_text(kind)? {
        Some((name.clone(), get(c, cache, &name)?))
    } else {
        None
    };
    if let Some((_, value)) = cached.filter(|(_, value)| !is_nullish(c, *value)) {
        return Ok(value);
    }
    let use_system = {
        let shared = node_state(c);
        let state = shared.borrow();
        let options = &state.config.cli;
        !options.enabled("--no-use-system-ca")
            && (options.enabled("--use-system-ca")
                || options.enabled("--use-openssl-ca")
                || std::env::var("NODE_USE_SYSTEM_CA").is_ok_and(|value| value == "1"))
    };
    let use_system = c.boolean(use_system);
    let undefined = c.undefined();
    let certificates = super::discovery::ca_certificates(c, undefined, &[kind, use_system])?;
    if let Some(name) = c.string_text(kind)? {
        set(c, cache, &name, certificates)?;
    }
    Ok(certificates)
}
