//! Starting, controlling and failing a TLS socket: the start and write operations, the
//! keylog and handshake timeout switches, and the error and release surfaces.

use super::*;

pub(crate) fn start(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args.first().copied().unwrap_or(receiver);
    let index = crate::modules::tls_shared_vm::sessions::owner(context, socket)?;
    if let Some(pending) = node_state(context)
        .borrow_mut()
        .modules
        .tls_contexts
        .sessions
        .entries[index]
        .pending
        .as_mut()
    {
        pending.start = crate::modules::net_shared_vm::encrypted::Start::Requested;
    }
    let undefined = context.undefined();
    upgrade(context, undefined, &[socket])?;
    if let Some(id) = physical_owner(context, socket)? {
        crate::modules::net_shared_vm::start_tls(&mut node_state(context).borrow_mut().tcp, id);
    }
    Ok(context.undefined())
}
/// `start_for_write` as the operation a socket's write calls where a session registered it
/// (`sessions::register`): an image whose code makes no TLS socket links none of this.
pub(crate) fn start_for_write_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    start_for_write(context, args.first().copied().unwrap_or(undefined))?;
    Ok(undefined)
}
fn start_for_write(context: &mut NativeContext<'_>, socket: RootId) -> Result<(), RootedError> {
    let Some(index) = crate::modules::tls_shared_vm::sessions::find_owner(context, socket)? else {
        return Ok(());
    };
    let id = physical_owner(context, socket)?;
    let shared = node_state(context);
    let needed = {
        let state = shared.borrow();
        state.modules.tls_contexts.sessions.entries[index]
            .pending
            .as_ref()
            .is_some_and(|pending| {
                pending.start == crate::modules::net_shared_vm::encrypted::Start::Dormant
            })
            || id.is_some_and(|id| crate::modules::net_shared_vm::tls_is_dormant(&state.tcp, id))
    };
    if needed {
        let undefined = context.undefined();
        start(context, undefined, &[socket])?;
    }
    Ok(())
}
/// `enableKeylogCallback()`: record the session's key log lines from now on, whether the
/// SSL still waits for its connection or the transport already runs it.
pub(crate) fn enable_keylog(
    context: &mut NativeContext<'_>,
    socket: RootId,
) -> Result<(), RootedError> {
    let enable = |ssl: &openssl::ssl::SslRef| {
        crate::modules::tls_shared_vm::contexts::with_announcements(ssl, |announcements| {
            let Ok(_) = announcements.keylog.demand_mut(());
        });
    };
    let session = crate::modules::tls_shared_vm::sessions::owner(context, socket)?;
    let shared = node_state(context);
    if let Some(pending) = &shared.borrow().modules.tls_contexts.sessions.entries[session].pending {
        enable(&pending.ssl);
        return Ok(());
    }
    if let Some(id) = physical_owner(context, socket)? {
        if let Some(ssl) = crate::modules::net_shared_vm::tls_info(&shared.borrow().tcp, id) {
            enable(ssl);
        }
    }
    Ok(())
}
/// The positive `handshakeTimeout` a socket's TLS options arm, in milliseconds.
pub(super) fn handshake_timeout(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<Option<RootId>, RootedError> {
    let timeout = get(context, options, "handshakeTimeout")?;
    Ok(context
        .rooted_value(timeout)
        .and_then(|value| value.as_number())
        .filter(|ms| *ms > 0.0)
        .map(|_| timeout))
}
pub(crate) fn tls_error(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let error = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let event = context.string_rooted("_tlsError");
    call_method(context, socket, "emit", &[event, error])?;
    let released = get(context, socket, "_controlReleased")?;
    Ok(if context.truthy_rooted(released)? {
        error
    } else {
        context.null()
    })
}
pub(crate) fn release_control(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let released = get(context, socket, "_controlReleased")?;
    if context.truthy_rooted(released)? {
        return Ok(context.boolean(false));
    }
    let yes = context.boolean(true);
    set(context, socket, "_controlReleased", yes)?;
    let error = context.string_rooted("error");
    let callback = get(context, socket, "_tlsError")?;
    call_method(context, socket, "removeListener", &[error, callback])?;
    Ok(yes)
}
pub(crate) fn transport_error(
    context: &mut NativeContext<'_>,
    socket: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = context
        .rooted_value(args[0])
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("TLS error owner missing"))? as u64;
    let shared = node_state(context);
    let stack = {
        let mut state = shared.borrow_mut();
        let index = state
            .modules
            .tls_contexts
            .transport_errors
            .iter()
            .position(|(owner, _)| *owner == id)
            .ok_or_else(|| RootedError::host("TLS error unavailable"))?;
        state
            .modules
            .tls_contexts
            .transport_errors
            .remove(index)
            .unwrap()
            .1
    };
    let error = crate::modules::crypto_error_shared_vm::create(context, &stack, true)?;
    call_method(context, socket, "destroy", &[error])?;
    Ok(context.undefined())
}
