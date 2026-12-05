//! The session's socket: the proxy `session.socket` answers with, the forwarding of `ref` and
//! `unref`, and the events of the socket bound to the session.

use super::teardown::close_session;
use super::*;

/// The socket a session is bound to, else `ERR_HTTP2_SOCKET_UNBOUND`.
fn bound_socket(c: &mut Context<'_>, session: RootId) -> Outcome {
    let socket = get_slot(c, session, Slot::Socket)?;
    if is_undefined(c, socket) {
        return Err(throw(c, Fault::SocketUnbound, &[]));
    }
    Ok(socket)
}

/// `session.socket`: the proxy over the session, cached once made.
pub(super) fn socket_proxy(c: &mut Context<'_>, session: RootId) -> Outcome {
    let cached = get_slot(c, session, Slot::ProxySocket)?;
    if c.is_object_rooted(cached)? {
        return Ok(cached);
    }
    let handler = class(c, Class::SessionSocketHandler)?;
    let proxy = proxy(c, session, handler)?;
    put_slot(c, session, Slot::ProxySocket, proxy)?;
    Ok(proxy)
}

/// The `get` trap of `session.socket`: the session's own members, refused socket members, or
/// the socket's property.
pub(super) fn proxy_get(c: &mut Context<'_>, session: RootId, property: RootId) -> Outcome {
    let name = c.string_text(property)?;
    match name.as_deref() {
        Some(name) if SESSION_OWNED.contains(&name) => {
            let value = get(c, session, name)?;
            bound(c, value, session)
        }
        Some(name) if SOCKET_MANIPULATION.contains(&name) => {
            Err(throw(c, Fault::NoSocketManipulation, &[]))
        }
        _ => {
            let socket = bound_socket(c, session)?;
            let value = c.get_property_rooted(socket, property)?;
            bound(c, value, socket)
        }
    }
}

/// The `set` trap of `session.socket`, routed as `proxy_get` routes its reads.
pub(super) fn proxy_set(
    c: &mut Context<'_>,
    session: RootId,
    property: RootId,
    value: RootId,
) -> Outcome {
    let name = c.string_text(property)?;
    match name.as_deref() {
        Some(name) if SESSION_OWNED.contains(&name) => put(c, session, name, value)?,
        Some(name) if SOCKET_MANIPULATION.contains(&name) => {
            return Err(throw(c, Fault::NoSocketManipulation, &[]));
        }
        _ => {
            let socket = bound_socket(c, session)?;
            c.set_property_rooted(socket, property, value, socket)?;
        }
    }
    Ok(c.boolean(true))
}

/// The `getPrototypeOf` trap of `session.socket`: the bound socket's prototype.
pub(super) fn proxy_prototype(c: &mut Context<'_>, session: RootId) -> Outcome {
    let socket = bound_socket(c, session)?;
    c.prototype_rooted(socket)
}

/// `session.ref()` and `session.unref()`, forwarded to the bound socket.
pub(super) fn ref_socket(c: &mut Context<'_>, session: RootId, member: Member) -> Outcome {
    let socket = get_slot(c, session, Slot::Socket)?;
    if c.truthy_rooted(socket)? {
        let name = if matches!(member, Member::Ref) {
            "ref"
        } else {
            "unref"
        };
        call_method(c, socket, name, &[])?;
    }
    Ok(c.undefined())
}

/// `socketOnError(error)`, on the bound socket.
pub(super) fn socket_error(
    c: &mut Context<'_>,
    socket: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    let session = get_slot(c, socket, Slot::BoundSession)?;
    if is_undefined(c, session) {
        return Ok(());
    }
    let code = get(c, error, "code")?;
    let reset = c.string_text(code)?.as_deref() == Some("ECONNRESET");
    let goaway = get_slot(c, session, Slot::GoawayCode)?;
    if reset && !is_null(c, goaway) {
        return call_method(c, session, "destroy", &[]).map(drop);
    }
    call_method(c, session, "destroy", &[error]).map(drop)
}

/// `socketOnClose()`, on the bound socket.
pub(super) fn socket_close(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let session = get_slot(c, socket, Slot::BoundSession)?;
    if is_undefined(c, session) {
        return Ok(());
    }
    let error = if connecting(c, session)? {
        Fault::SocketClosed.error(c, &[])?
    } else {
        c.null()
    };
    let (open, pending) = stream_objects(c, session)?;
    let cancel = c.number(f64::from(ErrorCode::Cancel as u32));
    for stream in open.into_iter().chain(pending) {
        call_method(c, stream, "close", &[cancel])?;
    }
    call_method(c, session, "close", &[])?;
    let code = c.number(f64::from(ErrorCode::NoError as u32));
    close_session(c, session, code, error)
}
