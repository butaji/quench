//! Readiness of pending connects, accepts, write completions and native connects.
use super::*;
use crate::modules::handle_state::errno_status;

pub(super) fn poll_connects(transport: &mut Transport) -> Vec<TransportEvent> {
    let mut events = Vec::new();
    let ready = transport
        .endpoints
        .iter()
        .filter_map(|(id, endpoint)| match endpoint {
            Endpoint::Connecting(connection) => connect_result(connection).map(|result| (id, result)),
            _ => None,
        })
        .collect::<Vec<_>>();
    for (id, result) in ready {
        settle_connect(transport, &mut events, id, result);
    }
    events
}

/// The result of a native connect, or `None` while its worker is still running.
fn connect_result(connection: &ConnectingSocket) -> Option<Result<SocketStream, ConnectFailure>> {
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
    result: Result<SocketStream, ConnectFailure>,
) {
    match result {
        Ok(stream) => {
            if complete_connect(transport, id, stream) {
                events.push(TransportEvent::Connected { socket: id });
            }
        }
        Err(failure) => fail_connect(transport, events, id, failure),
    }
}

fn complete_connect(transport: &mut Transport, id: u64, stream: SocketStream) -> bool {
    transport
        .endpoints
        .transition(id, |endpoint| match endpoint {
            Endpoint::Connecting(connection) => {
                apply_connect_options(&stream, connection.options);
                let mut socket = SharedSocket::new(
                    stream,
                    connection.read_demand,
                    connection.referenced.has_ref(),
                );
                socket.pending_write = connection.pending_write;
                (Some(Endpoint::Socket(socket)), true)
            }
            other => (Some(other), false),
        })
        == Some(true)
}

fn fail_connect(
    transport: &mut Transport,
    events: &mut Vec<TransportEvent>,
    id: u64,
    failure: ConnectFailure,
) {
    let referenced = transport
        .endpoints
        .transition(id, |endpoint| match endpoint {
            Endpoint::Connecting(connection) => (None, Some(connection.referenced.has_ref())),
            other => (Some(other), None),
        })
        .flatten();
    if let Some(referenced) = referenced {
        request_socket_close(transport, id, referenced);
        events.push(connect_error_event(id, failure));
    }
}

fn connect_error_event(id: u64, failure: ConnectFailure) -> TransportEvent {
    match failure {
        ConnectFailure::Tcp(failure) => TransportEvent::ConnectError {
            socket: id,
            failure,
        },
        #[cfg(unix)]
        ConnectFailure::Local { error, path } => TransportEvent::LocalConnectError {
            socket: id,
            error,
            path,
        },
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
    let accepted = transport
        .endpoints
        .iter()
        .filter_map(|(listener_id, endpoint)| match endpoint {
            Endpoint::Listener(listener) => Some((listener_id, listener.socket()?)),
            _ => None,
        })
        .flat_map(|(listener_id, listener)| {
            let mut incoming = Vec::new();
            while let Ok(stream) = listener.accept() {
                incoming.push((listener_id, stream));
            }
            incoming
        })
        .collect::<Vec<_>>();
    let mut events = Vec::with_capacity(accepted.len());
    for (listener, stream) in accepted {
        if stream.set_nonblocking(true).is_err() {
            continue;
        }
        let Ok(socket) =
            transport.insert_endpoint(Endpoint::Socket(SharedSocket::new(stream, ReadDemand::Active, true)))
        else {
            continue;
        };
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
    let ready = transport
        .endpoints
        .iter()
        .filter_map(|(id, endpoint)| match endpoint {
            Endpoint::NativeConnecting(connection) => match connection.socket.connect_ready() {
                Ok(false) => None,
                Ok(true) => Some((id, Ok(()))),
                Err(error) => Some((id, Err(error))),
            },
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut events = Vec::with_capacity(ready.len());
    for (id, result) in ready {
        if let Some(event) = transport
            .endpoints
            .transition(id, |endpoint| settle_native_connect(endpoint, result))
            .flatten()
        {
            events.push(event);
        }
    }
    events
}

fn settle_native_connect(
    endpoint: Endpoint,
    result: std::io::Result<()>,
) -> (Option<Endpoint>, Option<TransportEvent>) {
    let Endpoint::NativeConnecting(connection) = endpoint else {
        return (Some(endpoint), None);
    };
    let request = connection.request;
    let (next, status) = match result {
        Ok(()) => {
            let referenced = connection.socket.referenced.has_ref();
            let stream = SocketStream::Plain(RawStream::Tcp(connection.socket.socket.into_stream()));
            (
                Endpoint::Socket(SharedSocket::new(stream, ReadDemand::Idle, referenced)),
                0,
            )
        }
        Err(error) => {
            // libuv keeps the actual failed TCP descriptor alive until close.
            let status = errno_status(&error, libc::EIO);
            (Endpoint::NativeUnbound(connection.socket), status)
        }
    };
    (
        Some(next),
        Some(TransportEvent::NativeConnectComplete { request, status }),
    )
}
