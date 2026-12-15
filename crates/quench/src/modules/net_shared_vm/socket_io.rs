//! Socket write, end, close and reference operations of the shared TCP projection.
use crate::modules::handle_state::RefState;
use super::*;

pub(crate) fn write(transport: &mut Transport, socket: u64, bytes: &[u8]) -> Result<(), String> {
    write_with(transport, socket, |pending| {
        pending.extend_from_slice(bytes)
    })
}

/// Queue bytes that `encode` appends straight to the socket's pending output,
/// so framing a borrowed payload needs no intermediate buffer. Node accepts writes as soon
/// as a socket is assigned, even while its native connection is pending: those flush once
/// the connect completes.
pub(crate) fn write_with(
    transport: &mut Transport,
    socket: u64,
    encode: impl FnOnce(&mut Vec<u8>),
) -> Result<(), String> {
    match transport.endpoints.get_mut(socket) {
        Some(Endpoint::Socket(stream)) => {
            encode(&mut stream.pending_write);
            Ok(())
        }
        Some(Endpoint::Connecting(connecting)) => {
            encode(&mut connecting.pending_write);
            Ok(())
        }
        _ => Err("shared TCP socket is not connected".to_owned()),
    }
}

/// Record the byte boundary for a guest stream write. Raw protocol writes
/// share the transport without creating guest completion callbacks.
pub(crate) fn write_with_completion(
    transport: &mut Transport,
    socket: u64,
    bytes: &[u8],
    raw: bool,
) -> Result<(), String> {
    write(transport, socket, bytes)?;
    let stream = transport
        .socket_mut(socket)
        .expect("write checked live socket");
    stream.raw_write = raw;
    stream.completions.push_back(WriteBoundary {
        end: stream.pending_write.len(),
        owner: WriteOwner::Guest,
    });
    // Match uv_try_write admission for plain native streams. Keep callback
    // boundaries until poll, including completely synchronous writes.
    if stream.write_failure.is_none()
        && (raw || matches!(&stream.stream, SocketStream::Plain(_)))
        && stream.write_offset < stream.pending_write.len()
    {
        match stream
            .stream
            .write_pending(&stream.pending_write, stream.write_offset, raw)
        {
            Ok(0) => stream.write_failure = Some(std::io::ErrorKind::WriteZero.into()),
            Ok(written) => stream.write_offset += written,
            Err(error) if crate::io_transient::is_transient(error.kind()) => {}
            Err(error) => stream.write_failure = Some(error),
        }
    }
    Ok(())
}

/// A TLS wrapper and its supplied net.Socket share a transport ID. The
/// current net socket root tracks the active wrapper; an older receiver is
/// the original raw socket and must keep raw TCP write/end semantics.
pub(super) fn is_raw_wrapped_socket(
    context: &mut NativeContext<'_>,
    socket: RootId,
    id: u64,
) -> Result<bool, RootedError> {
    let state = node_state(context);
    let current = state
        .borrow()
        .net
        .sockets
        .get(&id)
        .map(|socket| socket.root);
    match current {
        Some(current) => Ok(!context.same_value_rooted(socket, current)?),
        None => Ok(false),
    }
}

/// Application bytes accepted by the native transport but not yet written.
/// Derive this from the write buffer: advancing/clearing it is the only owner
/// of transport progress. Connecting and closed sockets have no native queue.
pub(crate) fn socket_write_queue_size(transport: &Transport, id: u64) -> usize {
    transport
        .socket(id)
        .map_or(0, |socket| socket.pending_write.len() - socket.write_offset)
}

pub(crate) fn socket_is_open(transport: &Transport, id: u64) -> bool {
    matches!(
        transport.endpoints.get(id),
        Some(Endpoint::Socket(_) | Endpoint::Connecting(_))
    )
}

pub(crate) fn is_connected(transport: &Transport, socket: u64) -> bool {
    transport.socket(socket).is_some()
}

pub(crate) fn end(transport: &mut Transport, socket: u64, raw: bool) -> Result<(), String> {
    if let Some(stream) = transport.socket_mut(socket) {
        stream.end_after_write = true;
        stream.raw_end_after_write = raw;
    }
    Ok(())
}

pub(crate) fn close_listener(transport: &mut Transport, listener: u64) {
    if let Some(listener) = transport.listener_mut(listener) {
        if matches!(listener.state, ListenerState::Open(_)) {
            listener.state = ListenerState::CloseRequested;
        }
    }
}

pub(crate) fn close_socket(transport: &mut Transport, id: u64) {
    let referenced = transport
        .endpoints
        .transition(id, |endpoint| match endpoint {
            Endpoint::Connecting(socket) => (None, Some(socket.referenced.has_ref())),
            Endpoint::Socket(socket) => (None, Some(socket.referenced.has_ref())),
            other => (Some(other), None),
        })
        .flatten();
    if let Some(referenced) = referenced {
        request_socket_close(transport, id, referenced);
    }
}

pub(crate) fn reset_socket(transport: &Transport, id: u64) -> std::io::Result<()> {
    let socket = transport
        .socket(id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::ENOTCONN))?;
    match socket.stream.raw() {
        RawStream::Tcp(stream) => {
            socket2::SockRef::from(stream).set_linger(Some(std::time::Duration::ZERO))
        }
        #[cfg(unix)]
        RawStream::Local(_) => Err(std::io::Error::from_raw_os_error(libc::EOPNOTSUPP)),
    }
}

pub(crate) fn get_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let timeout = node_state(context)
        .borrow()
        .net
        .auto_select_family_attempt_timeout;
    Ok(context.number(timeout as f64))
}

pub(crate) fn set_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let timeout = crate::modules::net_options_shared_vm::attempt_timeout(context, value, "value")?;
    node_state(context)
        .borrow_mut()
        .net
        .auto_select_family_attempt_timeout = timeout;
    Ok(context.undefined())
}

pub(crate) fn listener_reference(transport: &mut Transport, id: u64, referenced: bool) {
    if let Some(listener) = transport.listener_mut(id) {
        listener.referenced = RefState::from(referenced);
    }
}
pub(crate) fn listener_has_ref(transport: &Transport, id: u64) -> Option<bool> {
    transport
        .listener(id)
        .map(|listener| listener.referenced.has_ref())
}

pub(crate) fn socket_reference(transport: &mut Transport, id: u64, referenced: bool) {
    match transport.endpoints.get_mut(id) {
        Some(Endpoint::Connecting(socket)) => socket.referenced = RefState::from(referenced),
        Some(Endpoint::Socket(socket)) => socket.referenced = RefState::from(referenced),
        _ => {
            if let Some(socket) = transport
                .closing_sockets
                .iter_mut()
                .find_map(|(existing, socket)| {
                    (*existing == CloseTarget::Stream(id)).then_some(socket)
                })
            {
                socket.referenced = RefState::from(referenced);
            }
        }
    }
}
pub(crate) fn socket_has_ref(transport: &Transport, id: u64) -> Option<bool> {
    match transport.endpoints.get(id) {
        Some(Endpoint::Connecting(socket)) => Some(socket.referenced.has_ref()),
        Some(Endpoint::Socket(socket)) => Some(socket.referenced.has_ref()),
        _ => transport
            .closing_sockets
            .iter()
            .find_map(|(existing, socket)| {
                (*existing == CloseTarget::Stream(id)).then_some(socket.referenced.has_ref())
            }),
    }
}

pub(crate) fn close_completed(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let key = context.host_function_data()?;
    let outcome = context.get_property_rooted(socket, key)?;
    let emit = crate::modules::js::get(context, socket, "emit")?;
    let event = context.string_rooted("close");
    let physical = args.get(1).copied().unwrap_or_else(|| context.undefined());
    if context.truthy_rooted(physical)? {
        context.call_rooted(emit, socket, &[event, outcome])?;
    } else {
        context.call_rooted(emit, socket, &[event])?;
    }
    Ok(context.undefined())
}
