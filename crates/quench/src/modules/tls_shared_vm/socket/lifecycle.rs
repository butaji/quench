//! Starting the TLS handshake on a connected transport, and replaying bytes already buffered by
//! the wrapped stream.
use super::*;

pub(crate) fn upgrade(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let root = args.first().copied().unwrap_or(receiver);
    let Some(socket) = physical_owner(context, root)? else {
        return Ok(context.undefined());
    };
    let index = super::super::sessions::owner(context, root)?;
    let shared = node_state(context);
    if !crate::modules::net_shared_vm::is_connected(&shared.borrow().tcp, socket) {
        return Ok(context.undefined());
    }
    let pending = {
        let mut state = shared.borrow_mut();
        let session = &mut state.modules.tls_contexts.sessions.entries[index];
        session
            .pending
            .take()
            .map(|pending| (pending.ssl, pending.role, pending.start_requested))
    };
    let Some((ssl, role, started)) = pending else {
        return Ok(context.undefined());
    };
    let result = crate::modules::net_shared_vm::encrypt(
        &mut shared.borrow_mut().tcp,
        socket,
        ssl,
        role,
        started,
    );
    result.map_err(|error| encrypt_failure(context, error))?;
    Ok(context.undefined())
}

fn encrypt_failure(
    context: &mut NativeContext<'_>,
    error: crate::modules::net_shared_vm::EncryptError,
) -> RootedError {
    match error {
        crate::modules::net_shared_vm::EncryptError::OpenSsl(error) => {
            crate::modules::crypto_error_shared_vm::decorated(context, error)
        }
        crate::modules::net_shared_vm::EncryptError::NotConnected => {
            RootedError::host("TLS transport is not connected")
        }
        crate::modules::net_shared_vm::EncryptError::AlreadyEncrypted => {
            RootedError::host("Nested TLS transport is not implemented")
        }
    }
}

pub(crate) fn init_read(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    if physical_owner(context, socket)?.is_none() {
        return Ok(context.undefined());
    }
    let handle = get(context, socket, "_handle")?;
    if !context.truthy_rooted(handle)? {
        return Ok(context.undefined());
    }
    let wrapped = args[1];
    if context.truthy_rooted(wrapped)? {
        replay_buffered(context, socket, wrapped)?;
    }
    let zero = context.number(0.0);
    call_method(context, socket, "read", &[zero])?;
    Ok(context.undefined())
}

/// Feeds the wrapped stream's buffered chunks into the TLS transport, in arrival order.
fn replay_buffered(
    context: &mut NativeContext<'_>,
    socket: RootId,
    wrapped: RootId,
) -> Result<(), RootedError> {
    let length = get(context, wrapped, "readableLength")?;
    if !context.truthy_rooted(length)? {
        return Ok(());
    }
    loop {
        let chunk = call_method(context, wrapped, "read", &[])?;
        if context
            .rooted_value(chunk)
            .is_some_and(|value| value.is_null())
        {
            break;
        }
        let bytes = context
            .view_bytes_rooted(chunk)
            .ok_or_else(|| RootedError::host("TLS buffered input is not a byte view"))?;
        let id = owner(context, socket)?;
        crate::modules::net_shared_vm::receive_tls(
            &mut node_state(context).borrow_mut().tcp,
            id,
            &bytes,
        );
    }
    Ok(())
}
