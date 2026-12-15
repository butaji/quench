//! Readiness of pending connects, accepts, write completions and native connects.
use super::*;
use crate::modules::handle_state::errno_status;

pub(super) fn poll_connects(transport: &mut Transport) -> Vec<TransportEvent> {
    let mut events = Vec::new();
    let ids = transport.connecting.keys().copied().collect::<Vec<_>>();
    for id in ids {
        let Some(result) = take_connect_result(transport, id) else {
            continue;
        };
        let connection = transport
            .connecting
            .remove(&id)
            .expect("observed connecting socket");
        settle_connect(transport, &mut events, id, connection, result);
    }
    events
}

/// The result of a native connect, or `None` while its worker is still running.
fn take_connect_result(
    transport: &Transport,
    id: u64,
) -> Option<Result<SocketStream, ConnectFailure>> {
    let connection = transport.connecting.get(&id)?;
    let ConnectCompletion::NativeRequest(receiver) = &connection.completion else {
        return None;
    };
    match receiver.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => {
            Some(Err(ConnectFailure::Tcp(TcpConnectFailure::WorkerStopped)))
        }
    }
}

/// A finished connect becomes a socket with its options applied, or closes with its error.
fn settle_connect(
    transport: &mut Transport,
    events: &mut Vec<TransportEvent>,
    id: u64,
    connection: ConnectingSocket,
    result: Result<SocketStream, ConnectFailure>,
) {
    let referenced = connection.referenced.has_ref();
    match result {
        Ok(stream) => {
            apply_connect_options(&stream, connection.options);
            let mut socket = SharedSocket::new(stream, connection.read_demand, referenced);
            socket.pending_write = connection.pending_write;
            transport.sockets.insert(id, socket);
            events.push(TransportEvent::Connected { socket: id });
        }
        Err(ConnectFailure::Tcp(failure)) => {
            request_socket_close(transport, id, referenced);
            events.push(TransportEvent::ConnectError {
                socket: id,
                failure,
            });
        }
        #[cfg(unix)]
        Err(ConnectFailure::Local { error, path }) => {
            request_socket_close(transport, id, referenced);
            events.push(TransportEvent::LocalConnectError {
                socket: id,
                error,
                path,
            });
        }
    }
}

/// The socket options a native connect requested, applied to its connected TCP stream.
fn apply_connect_options(stream: &SocketStream, options: TcpOptions) {
    let RawStream::Tcp(tcp) = stream.raw() else {
        return;
    };
    if let Some(enabled) = options.no_delay {
        let _ = tcp.set_nodelay(enabled);
    }
    if let Some(keep_alive) = options.keep_alive {
        let _ = apply_tcp_keep_alive(tcp, keep_alive);
    }
    if let Some(tos) = options.type_of_service {
        let _ = apply_tcp_type_of_service(tcp, tos);
    }
}

pub(super) fn poll_accepts(transport: &mut Transport) -> Vec<TransportEvent> {
    let listeners = transport
        .listeners
        .iter_mut()
        .flat_map(|(listener_id, listener)| {
            let mut accepted = Vec::new();
            let Some(listener) = listener.socket() else {
                return accepted;
            };
            loop {
                match listener.accept() {
                    Ok(stream) => accepted.push((*listener_id, stream)),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
            accepted
        })
        .collect::<Vec<_>>();
    let mut events = Vec::with_capacity(listeners.len());
    for (listener, stream) in listeners {
        if stream.set_nonblocking(true).is_err() {
            continue;
        }
        let Ok(socket) = transport.id() else {
            continue;
        };
        transport
            .sockets
            .insert(socket, SharedSocket::new(stream, ReadDemand::Active, true));
        events.push(TransportEvent::Accepted { listener, socket });
    }
    events
}

pub(super) fn poll_write_completions(
    socket: &mut SharedSocket,
    id: u64,
    events: &mut Vec<TransportEvent>,
) {
    while socket
        .completions
        .front()
        .is_some_and(|boundary| boundary.end <= socket.write_offset)
    {
        let boundary = socket
            .completions
            .pop_front()
            .expect("checked completion boundary");
        events.push(match boundary.owner {
            WriteOwner::Guest => TransportEvent::WriteComplete { socket: id },
            WriteOwner::Native(request) => TransportEvent::NativeWriteComplete { request },
        });
    }
}

pub(super) fn poll_native_connects(transport: &mut Transport) -> Vec<TransportEvent> {
    let ids = transport
        .native_tcp_connecting
        .keys()
        .copied()
        .collect::<Vec<_>>();
    let mut events = Vec::new();
    for id in ids {
        let result = match transport.native_tcp_connecting[&id].socket.connect_ready() {
            Ok(false) => continue,
            Ok(true) => Ok(()),
            Err(error) => Err(error),
        };
        let connection = transport
            .native_tcp_connecting
            .remove(&id)
            .expect("observed native connect");
        let request = connection.request;
        let status = match result {
            Ok(()) => {
                let referenced = connection.socket.referenced.has_ref();
                let stream = SocketStream::Plain(RawStream::Tcp(connection.socket.socket.into_stream()));
                transport
                    .sockets
                    .insert(id, SharedSocket::new(stream, ReadDemand::Idle, referenced));
                0
            }
            Err(error) => {
                // libuv keeps the actual failed TCP descriptor alive until close.
                transport.native_tcp_unbound.insert(id, connection.socket);
                errno_status(&error, libc::EIO)
            }
        };
        events.push(TransportEvent::NativeConnectComplete { request, status });
    }
    events
}
