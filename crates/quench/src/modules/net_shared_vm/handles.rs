//! Endpoint IDs of descriptors, timeouts, IPC handle transfer and registration.
use super::*;
use crate::modules::node_errors_shared_vm::ensure;

pub(crate) fn optional_server_id(
    context: &mut NativeContext<'_>,
    server: RootId,
) -> Result<Option<u64>, RootedError> {
    let key = context.string_rooted("__quenchNetServerId");
    let value = context.get_property_rooted(server, key)?;
    Ok(context
        .rooted_value(value)
        .and_then(Value::as_number)
        .filter(|id| id.is_finite() && id.fract() == 0.0 && *id >= 0.0)
        .map(|id| id as u64))
}

pub(crate) fn socket_id(
    context: &mut NativeContext<'_>,
    socket: RootId,
) -> Result<u64, RootedError> {
    let key = context.string_rooted("__quenchNetSocketId");
    let value = context.get_property_rooted(socket, key)?;
    context
        .rooted_value(value)
        .and_then(Value::as_number)
        .filter(|id| id.is_finite() && id.fract() == 0.0 && *id >= 0.0)
        .map(|id| id as u64)
        .ok_or_else(|| RootedError::host("net socket identifier is invalid"))
}

/// Return the live descriptor for a TCP socket supplied as child stdio.
/// `child_process` duplicates this descriptor before handing it to the child,
/// so the parent socket remains usable while the child writes to its endpoint.
#[cfg(unix)]
pub(crate) fn child_stdio_socket_descriptor(
    context: &mut NativeContext<'_>,
    socket: RootId,
) -> Result<Option<i32>, RootedError> {
    let Ok(id) = socket_id(context, socket) else {
        return Ok(None);
    };
    let shared = node_state(context);
    let state = shared.borrow();
    let fd = native_tcp_fd(&state.tcp, id);
    Ok((fd >= 0).then_some(fd))
}

#[cfg(not(unix))]
pub(crate) fn child_stdio_socket_descriptor(
    _: &mut NativeContext<'_>,
    _: RootId,
) -> Result<Option<i32>, RootedError> {
    Ok(None)
}

pub(crate) fn register_socket(
    context: &mut NativeContext<'_>,
    socket: RootId,
    id: u64,
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let key = context.string_rooted("__quenchNetSocketId");
    let id_value = context.number(id as f64);
    ensure(
        !context.set_property_rooted(socket, key, id_value, socket)?,
        || RootedError::host("cannot tag net socket"),
    )?;
    let retained = context.retain(socket)?;
    shared.borrow_mut().net.sockets.insert(
        id,
        crate::host::node_host::NetSocket {
            root: retained,
            encoding: None,
            parent_server: None,
            write_callbacks: VecDeque::new(),
        },
    );
    // A public Socket now owns delivery even when it adopts an active raw handle.
    crate::modules::stream_binding::release_reader(context, id);
    crate::modules::net_reference_shared_vm::install_socket_handle(context, id, socket)?;
    Ok(socket)
}

/// Duplicate a live plain TCP socket for Node's `child.send(message, socket,
/// { keepOpen: true })` IPC handle transfer. Passing the duplicate with
/// SCM_RIGHTS leaves the sender's socket usable, as Node's keep-open mode does.
#[cfg(unix)]
pub(crate) fn ipc_socket_handle(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<Option<std::os::fd::OwnedFd>, RootedError> {
    use std::os::fd::AsFd;

    let Ok(id) = socket_id(context, handle) else {
        return Ok(None);
    };
    let shared = node_state(context);
    let state = shared.borrow();
    let Some(socket) = state.tcp.socket(id) else {
        return Ok(None);
    };
    let SocketStream::Plain(RawStream::Tcp(stream)) = &socket.stream else {
        return Ok(None);
    };
    stream
        .as_fd()
        .try_clone_to_owned()
        .map(Some)
        .map_err(|error| RootedError::host(format!("cannot duplicate TCP socket: {error}")))
}

/// Close the sender's Socket after a successful default (non-keep-open) IPC
/// transfer. This is called only after the descriptor is on the IPC channel.
#[cfg(unix)]
pub(crate) fn close_ipc_socket(
    context: &mut NativeContext<'_>,
    socket: RootId,
) -> Result<(), RootedError> {
    if socket_id(context, socket).is_err() {
        return Ok(());
    }
    let key = context.string_rooted("destroy");
    let destroy = context.get_property_rooted(socket, key)?;
    context.call_rooted(destroy, socket, &[])?;
    Ok(())
}
