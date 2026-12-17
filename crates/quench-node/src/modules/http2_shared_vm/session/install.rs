//! Installs the session classes: `Http2Session` and its server and client subclasses, the
//! socket listeners, the `nodejs.rejection` capture and the socket proxy's handler.

use super::*;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;

/// Install the session classes.
pub(in super::super) fn build(c: &mut Context<'_>) -> Result<(), RootedError> {
    let session = install_session(c)?;
    install_server(c, session)?;
    install_client(c, session)?;
    let socket_error = closure(c, Member::SocketError, &[])?;
    set_class(c, Class::SocketError, socket_error)?;
    let socket_close = closure(c, Member::SocketClose, &[])?;
    set_class(c, Class::SocketClose, socket_close)
}

/// `Http2Session`, its prototype and the socket proxy handler.
fn install_session(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let emitter = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.class(crate::modules::stream_shared_vm::Class::Emitter)
    })?;
    let session = constructor(c, Member::Construct, "Http2Session")?;
    crate::modules::stream_shared_vm::inherit(c, session, emitter)?;
    let prototype = get(c, session, "prototype")?;
    install_session_accessors(c, prototype)?;
    install_session_methods(c, prototype)?;
    set_class(c, Class::Http2Session, session)?;
    let handler = proxy_handler(
        c,
        &[
            ("get", Member::ProxyGet),
            ("set", Member::ProxySet),
            ("getPrototypeOf", Member::ProxyPrototype),
        ],
    )?;
    set_class(c, Class::SessionSocketHandler, handler)?;
    Ok(session)
}

/// The session prototype's accessors.
fn install_session_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    accessors(
        c,
        prototype,
        &[
            ("encrypted", Member::Encrypted, None),
            ("alpnProtocol", Member::AlpnProtocol, None),
            ("originSet", Member::OriginSet, None),
            ("connecting", Member::Connecting, None),
            ("closed", Member::Closed, None),
            ("destroyed", Member::Destroyed, None),
            ("socket", Member::Socket, None),
            ("type", Member::Type, None),
            ("goawayCode", Member::GoawayCode, None),
            ("goawayLastStreamID", Member::GoawayLastStreamId, None),
            ("pendingSettingsAck", Member::PendingSettingsAck, None),
            ("state", Member::State, None),
            ("localSettings", Member::LocalSettings, None),
            ("remoteSettings", Member::RemoteSettings, None),
        ],
    )
}

/// The session prototype's methods, the `nodejs.rejection` capture and `inspect`.
fn install_session_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    class_methods(
        c,
        prototype,
        &[
            ("setNextStreamID", Member::SetNextStreamId),
            ("setLocalWindowSize", Member::SetLocalWindowSize),
            ("ping", Member::Ping),
            ("settings", Member::Settings),
            ("goaway", Member::Goaway),
            ("destroy", Member::Destroy),
            ("close", Member::Close),
            ("_onTimeout", Member::OnTimeout),
            ("ref", Member::Ref),
            ("unref", Member::Unref),
        ],
    )?;
    crate::modules::host_members::methods(c, prototype, &[("setTimeout", Member::SetTimeout)])?;
    let capture =
        crate::modules::stream_shared_vm::utils::registered_symbol(c, "nodejs.rejection")?;
    let rejection = closure(c, Member::CaptureRejection, &[])?;
    define_data(
        c,
        prototype,
        &[(Key::Rooted(capture), rejection)],
        Attrs::HIDDEN,
    )?;
    install_inspect(c, prototype, Member::Inspect)
}

/// `ServerHttp2Session`, inheriting the session's prototype.
fn install_server(c: &mut Context<'_>, session: RootId) -> Result<(), RootedError> {
    let server = constructor(c, Member::ServerConstruct, "ServerHttp2Session")?;
    crate::modules::stream_shared_vm::inherit(c, server, session)?;
    let prototype = get(c, server, "prototype")?;
    accessors(c, prototype, &[("server", Member::Server, None)])?;
    class_methods(
        c,
        prototype,
        &[("altsvc", Member::Altsvc), ("origin", Member::Origin)],
    )?;
    set_class(c, Class::ServerHttp2Session, server)
}

/// `ClientHttp2Session`, inheriting the session's prototype.
fn install_client(c: &mut Context<'_>, session: RootId) -> Result<(), RootedError> {
    let client = constructor(c, Member::ClientConstruct, "ClientHttp2Session")?;
    crate::modules::stream_shared_vm::inherit(c, client, session)?;
    let prototype = get(c, client, "prototype")?;
    class_methods(c, prototype, &[("request", Member::Request)])?;
    set_class(c, Class::ClientHttp2Session, client)
}
