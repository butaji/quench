//! Transferred handles: the duplicate descriptor a sent TCP handle leaves behind, and the
//! closing of a transferred socket through the public Socket that owns it.
use super::*;

/// Node's socket handle conversion passes `_handle` to the IPC transport.
/// Resolve that registered native handle identity and duplicate its TCP fd
/// alongside the public Socket form accepted by `ipc_socket_handle`.
#[cfg(unix)]
pub(super) fn duplicate_native_handle(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<Option<OwnedFd>, RootedError> {
    use std::os::fd::FromRawFd;

    let Some(id) = crate::modules::net_reference_shared_vm::optional_handle_id(context, handle)?
    else {
        return Ok(None);
    };
    let fd = {
        let shared = node_state(context);
        let state = shared.borrow();
        crate::modules::net_shared_vm::native_tcp_fd(&state.tcp, id)
    };
    if fd < 0 {
        return Ok(None);
    }
    let duplicate = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    if duplicate < 0 {
        return Err(RootedError::host(format!(
            "cannot duplicate IPC TCP handle: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(Some(unsafe { OwnedFd::from_raw_fd(duplicate) }))
}

/// Closes a transferred handle's transport: through its public Socket when one owns it, else
/// its raw native handle or the handle's own `close` method.
#[cfg(unix)]
pub(super) fn close_transferred_socket_handle(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<(), RootedError> {
    // A public net.Socket owns the native handle and its destroy path also
    // updates the server's connection bookkeeping and emits `close`. Closing
    // its `_handle` directly skips that lifecycle and leaves server.close()
    // waiting forever. The direct native-handle path is only for raw handles.
    if let Ok(id) = crate::modules::net_shared_vm::socket_id(context, handle) {
        // ChildProcess.send() keeps the public Socket as the post-send handle
        // on this path. Its native handle has already been detached by the
        // Node conversion step, so the regular destroy hook can no longer
        // drain the native listener's connection set. Use the same explicit
        // transferred-socket cleanup as the native-handle path below.
        return destroy_transferred_public_socket(context, handle, id);
    }
    if let Some(id) = crate::modules::net_reference_shared_vm::optional_handle_id(context, handle)?
    {
        if close_native_handle(context, handle, id)? {
            return Ok(());
        }
    }
    crate::modules::net_shared_vm::close_ipc_socket(context, handle)
}

/// Closes the raw native handle `id` through the public Socket that owns it, its socket or
/// its own `close`. Returns whether one of those closed it; otherwise the caller closes it.
#[cfg(unix)]
fn close_native_handle(
    context: &mut NativeContext<'_>,
    handle: RootId,
    id: u64,
) -> Result<bool, RootedError> {
    // Node detaches `socket._handle` before calling postSend. Closing that
    // native handle directly leaves the public accepted Socket's
    // `parent_server` bookkeeping alive, so `server.close()` never drains.
    // Route transferred handles owned by a public Socket through its
    // destroy path; raw native handles still use close() below.
    let owner_key = crate::modules::net_reference_shared_vm::owner_symbol(context)?;
    let owner = context.get_property_rooted(handle, owner_key)?;
    if context.truthy_rooted(owner)? && context.is_object_rooted(owner)? {
        destroy_transferred_public_socket(context, owner, id)?;
        return Ok(true);
    }
    let socket = node_state(context)
        .borrow()
        .net
        .sockets
        .get(&id)
        .map(|socket| socket.root);
    if let Some(socket) = socket {
        destroy_transferred_public_socket(context, socket, id)?;
        return Ok(true);
    }
    let key = context.string_rooted("close");
    let close = context.get_property_rooted(handle, key)?;
    if context.is_callable_rooted(close)? {
        context.call_rooted(close, handle, &[])?;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(unix)]
pub(crate) fn destroy_transferred_public_socket(
    context: &mut NativeContext<'_>,
    socket: RootId,
    id: u64,
) -> Result<(), RootedError> {
    detach_public_socket(context, socket)?;
    // The child_process send conversion detaches the native handle before
    // its post-send close callback runs. Some Node paths leave the source
    // Socket object alive after that detachment, so its public destroy hook
    // can complete without closing the underlying transport. Make descriptor
    // ownership explicit here; close_socket is idempotent if destroy already
    // queued the native close.
    {
        let shared = node_state(context);
        crate::modules::net_shared_vm::close_socket(&mut shared.borrow_mut().tcp, id);
    }
    // Give the public Socket destroy hook a chance to decrement
    // server._connections before removing the native listener identity. The
    // earlier order made the still-owned check below false unconditionally,
    // so detached sockets could leave server.close() waiting forever.
    let still_owned = node_state(context)
        .borrow()
        .net
        .servers
        .values()
        .any(|server| server.connections.contains(&id));
    if still_owned {
        crate::modules::net_server_admission::socket_destroyed(context, socket, Some(id))?;
    }
    // The transferred handle has been closed on the sending side. Ensure the
    // transport's listener set is drained even if Socket._destroy had already
    // cleared its public _server link.
    {
        let shared = node_state(context);
        for server in shared.borrow_mut().net.servers.values_mut() {
            server.connections.remove(&id);
        }
    }
    Ok(())
}

/// Clears a transferred public socket's HTTP and server bookkeeping and runs its destroy hook.
#[cfg(unix)]
fn detach_public_socket(
    context: &mut NativeContext<'_>,
    socket: RootId,
) -> Result<(), RootedError> {
    // A socket passed to an HTTP child is no longer usable by the HTTP server
    // which owned it. Drop the HTTP bookkeeping alongside the native handle so
    // the source Socket does not retain a parser, response, or timeout after
    // the transfer has completed.
    crate::modules::net_class_shared_vm::clear_timeout_timer(context, socket)?;
    let null = context.null();
    for name in ["parser", "_httpMessage"] {
        let key = context.string_rooted(name);
        context.set_property_rooted(socket, key, null, socket)?;
    }

    // Node's net.Socket send conversion already decrements
    // socket.server._connections before postSend closes the native handle.
    // Our public destroy hook normally decrements _server as well, so retain
    // the socket's public server property but clear this close-accounting link
    // to avoid decrementing the same transferred connection twice.
    let server_key = context.string_rooted("_server");
    context.set_property_rooted(socket, server_key, null, socket)?;
    let key = context.string_rooted("destroy");
    let destroy = context.get_property_rooted(socket, key)?;
    if context.is_callable_rooted(destroy)? {
        context.call_rooted(destroy, socket, &[])?;
    }
    Ok(())
}

pub(crate) fn close_transferred_handle(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("IPC transferred handle is missing"))?;
    #[cfg(unix)]
    let closed = close_transferred_socket_handle(context, handle);
    #[cfg(not(unix))]
    let closed: Result<(), RootedError> = Ok(());
    context.release_root(handle);
    closed?;
    Ok(context.undefined())
}
