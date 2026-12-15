//! The exports of the `tls` module: the `TLSSocket` and `Server` classes, the functions it
//! hands out, and the key log listeners the facade keeps.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::host_members::{constructor, function, methods};

/// The `TLSSocket` class, inheriting `net.Socket`, with the methods its session drives.
pub(super) fn socket_class(c: &mut Context<'_>, net: RootId) -> Outcome {
    let socket = constructor(c, Surface::TlsSocket, "TLSSocket")?;
    let prototype = get(c, socket, "prototype")?;
    methods(
        c,
        prototype,
        &[
            ("getProtocol", Surface::GetProtocol),
            ("getPeerCertificate", Surface::GetPeerCertificate),
            ("getCertificate", Surface::GetCertificate),
            ("getPeerX509Certificate", Surface::GetPeerX509Certificate),
            ("getX509Certificate", Surface::GetX509Certificate),
            ("getCipher", Surface::GetCipher),
            ("getSession", Surface::GetSession),
            ("getTLSTicket", Surface::GetTlsTicket),
            ("isSessionReused", Surface::IsSessionReused),
            ("destroySoon", Surface::DestroySoon),
            ("_start", Surface::Start),
            ("_tlsError", Surface::TlsError),
            ("_emitTLSError", Surface::EmitTlsError),
            ("_handleTimeout", Surface::HandleTimeout),
            ("_releaseControl", Surface::ReleaseControl),
        ],
    )?;
    inherit(c, socket, net, "Socket")?;
    Ok(socket)
}

/// The `Server` class, inheriting `net.Server`, with its rejection handler and ticket keys.
pub(super) fn server_class(c: &mut Context<'_>, net: RootId) -> Outcome {
    let server = constructor(c, Surface::Server, "Server")?;
    let prototype = get(c, server, "prototype")?;
    let rejection = {
        let global = c.global_root()?;
        let symbol = get(c, global, "Symbol")?;
        let key = c.string_rooted("nodejs.rejection");
        call_method(c, symbol, "for", &[key])?
    };
    let handler = function(c, Surface::ServerRejection, "", &[])?;
    install_members(
        c,
        prototype,
        &[Member::Data(Key::Rooted(rejection), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[handler],
    )?;
    methods(
        c,
        prototype,
        &[
            ("setSecureContext", Surface::SetSecureContext),
            ("setTicketKeys", Surface::SetTicketKeys),
            ("getTicketKeys", Surface::GetTicketKeys),
            ("addContext", Surface::AddContext),
        ],
    )?;
    inherit(c, server, net, "Server")?;
    Ok(server)
}

/// The functions of the module object: the cipher list, the bundled roots, and the
/// certificate, identity and ALPN helpers.
pub(super) fn export_functions(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let ciphers = function(c, Surface::GetCiphers, "getCiphers", &[])?;
    set(c, module, "getCiphers", ciphers)?;
    crate::modules::tls_shared_vm::bundled::install(c, module)?;
    for (name, member) in [
        ("getCACertificates", Surface::GetCaCertificates),
        (
            "setDefaultCACertificates",
            Surface::SetDefaultCaCertificates,
        ),
        ("convertALPNProtocols", Surface::ConvertAlpnProtocols),
        ("checkServerIdentity", Surface::CheckServerIdentity),
    ] {
        let value = function(c, member, name, &[])?;
        set(c, module, name, value)?;
    }
    Ok(())
}

/// The classes and entry points of the module object, shared with the facade.
pub(super) fn export_classes(
    c: &mut Context<'_>,
    api: RootId,
    module: RootId,
    socket: RootId,
    server: RootId,
) -> Result<(), RootedError> {
    let create = get(c, api, "createSecureContext")?;
    set(c, module, "createSecureContext", create)?;
    let secure_context = get(c, api, "SecureContext")?;
    set(c, module, "SecureContext", secure_context)?;
    set(c, module, "TLSSocket", socket)?;
    set(c, module, "Server", server)?;
    let create_server = function(c, Surface::CreateServer, "createServer", &[])?;
    set(c, module, "createServer", create_server)?;
    let connect = function(c, Surface::Connect, "connect", &[])?;
    set(c, module, "connect", connect)?;
    Ok(())
}

/// The key log listeners the facade keeps for each server socket and new listener.
pub(super) fn export_keylog_listeners(c: &mut Context<'_>, api: RootId) -> Result<(), RootedError> {
    for (field, member, name) in [
        (
            KEYLOG_NEW_LISTENER,
            Surface::KeylogNewListener,
            "keylogNewListener",
        ),
        (
            SERVER_SOCKET_KEYLOG,
            Surface::ServerSocketKeylog,
            "onSocketKeylog",
        ),
    ] {
        let listener = function(c, member, name, &[])?;
        set(c, api, field, listener)?;
    }
    Ok(())
}
