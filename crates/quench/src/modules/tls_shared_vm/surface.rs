//! The public `tls` surface (lib/tls.js, lib/_tls_wrap.js, lib/_tls_common.js): the
//! `SecureContext` facades, `TLSSocket` and `Server` over the native session operations,
//! and the module functions.

use crate::modules::host_member_groups::member_groups;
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

member_groups! {
    enum SurfaceGroup for Surface {
        Context(ContextMember) => [
            NativeSecureContext, NativeExternal, SecureContext, CreateSecureContext, CreateServer, Server,
        ],
        Server(ServerMember) => [
            SetSecureContext, ServerRejection, ServerSocketKeylog, KeylogNewListener, SetTicketKeys,
            GetTicketKeys, AddContext, HandleTimeout,
        ],
        Module(ModuleMember) => [
            GetCiphers, ConvertAlpnProtocols, GetCaCertificates, SetDefaultCaCertificates,
            CheckServerIdentity, GetPeerX509Certificate, GetX509Certificate,
        ],
        Info(InfoMember) => [
            GetProtocol, GetPeerCertificate, GetCertificate, GetCipher, GetSession, GetTlsTicket,
            IsSessionReused,
        ],
        Socket(SocketMember) => [TlsSocket, Connect, Start, TlsError, EmitTlsError, ReleaseControl],
        Connection(ConnectionMember) => [DestroySoon, ConnectEnd, ConnectError],
    }
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match SurfaceGroup::of(current::<Surface>(c)?) {
        SurfaceGroup::Context(surface) => context_member(c, this, args, surface),
        SurfaceGroup::Server(surface) => server_member(c, this, args, surface),
        SurfaceGroup::Module(surface) => module_member(c, this, args, surface),
        SurfaceGroup::Info(surface) => info_member(c, this, args, surface),
        SurfaceGroup::Socket(surface) => socket_member(c, this, args, surface),
        SurfaceGroup::Connection(surface) => connection_member(c, this, args, surface),
    }
}

/// The context facades and the constructors that build a secure context or a server.
fn context_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: ContextMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        ContextMember::NativeSecureContext => super::contexts::register(c, undefined, &[this]),
        ContextMember::NativeExternal => {
            let error = c.type_error_rooted("Illegal invocation")?;
            Err(c.throw(error))
        }
        ContextMember::SecureContext => {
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
        ContextMember::CreateSecureContext => super::facade::create(c, undefined, &[at(0)]),
        ContextMember::CreateServer => super::server::create(c, undefined, &[at(0), at(1)]),
        ContextMember::Server => construct_server(c, this, args),
    }
}

/// The server's keylog, ticket, context registry and handshake-timeout members.
fn server_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: ServerMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        ServerMember::SetSecureContext => super::server::set_context(c, this, &[at(0)]),
        ServerMember::ServerRejection => server_rejection(c, this, args),
        ServerMember::ServerSocketKeylog => server_socket_keylog(c, this, args),
        ServerMember::KeylogNewListener => keylog_new_listener(c, this, args),
        ServerMember::SetTicketKeys => ticket_keys(c, this, args, Surface::SetTicketKeys),
        ServerMember::GetTicketKeys => ticket_keys(c, this, args, Surface::GetTicketKeys),
        ServerMember::AddContext => add_context(c, this, args),
        ServerMember::HandleTimeout => handle_timeout(c, this),
    }
}

/// The module functions and the certificate projections they share with sockets.
fn module_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: ModuleMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        ModuleMember::GetCiphers => super::discovery::ciphers(c, undefined, &[]),
        ModuleMember::ConvertAlpnProtocols => {
            convert_alpn_protocols(c, at(0), at(1))?;
            Ok(undefined)
        }
        ModuleMember::GetCaCertificates => ca_certificates(c, at(0)),
        ModuleMember::SetDefaultCaCertificates => set_default_ca_certificates(c, at(0)),
        ModuleMember::CheckServerIdentity => {
            super::identity::check_server_identity(c, undefined, &[at(0), at(1)])
        }
        ModuleMember::GetPeerX509Certificate => {
            let yes = c.boolean(true);
            let certificate = call_method(c, this, "getPeerCertificate", &[yes])?;
            x509(c, certificate)
        }
        ModuleMember::GetX509Certificate => {
            let certificate = call_method(c, this, "getCertificate", &[])?;
            x509(c, certificate)
        }
    }
}

/// The session queries a TLSSocket answers.
fn info_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: InfoMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        InfoMember::GetProtocol => info(c, this, "protocol", &[]),
        InfoMember::GetPeerCertificate => info(c, this, "peerCertificate", &[at(0)]),
        InfoMember::GetCertificate => info(c, this, "certificate", &[]),
        InfoMember::GetCipher => info(c, this, "cipher", &[]),
        InfoMember::GetSession => info(c, this, "session", &[]),
        InfoMember::GetTlsTicket => info(c, this, "ticket", &[]),
        InfoMember::IsSessionReused => info(c, this, "sessionReused", &[]),
    }
}

/// Construction and the connect and control operations of a TLSSocket.
fn socket_member(c: &mut Context<'_>, this: RootId, args: &[RootId], surface: SocketMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        SocketMember::TlsSocket => construct_socket(c, this, args),
        SocketMember::Connect => connect(c, args),
        SocketMember::Start => super::socket::start(c, undefined, &[this]),
        SocketMember::TlsError => super::socket::tls_error(c, undefined, &[this, at(0)]),
        SocketMember::EmitTlsError => {
            emit_tls_error(c, this, at(0))?;
            Ok(undefined)
        }
        SocketMember::ReleaseControl => super::socket::release_control(c, undefined, &[this]),
    }
}

/// The connection-end handlers that a TLSSocket's connect path installs.
fn connection_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    surface: ConnectionMember,
) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match surface {
        ConnectionMember::DestroySoon => destroy_soon(c, this),
        ConnectionMember::ConnectEnd => connect_end(c, this),
        ConnectionMember::ConnectError => connect_error(c, this, at(0)),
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
