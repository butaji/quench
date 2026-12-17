//! One readiness pass over each delivered socket: TLS handshake, queued writes, write end, reads.
use super::*;
use crate::modules::handle_state::Ends;

/// Why a socket's pass stopped early: nothing is ready yet, or the socket failed and its error
/// event is already queued.
enum Halt {
    Pending,
    Failed,
}

pub(super) fn poll_sockets(transport: &mut Transport) -> Vec<TransportEvent> {
    let mut events = Vec::new();
    let mut terminal = Vec::new();
    let Transport {
        endpoints,
        read_buffer,
        ..
    } = transport;
    for (id, endpoint) in endpoints.iter_mut() {
        let Endpoint::Socket(socket) = endpoint else {
            continue;
        };
        if !matches!(socket.delivery, DeliveryPhase::Delivered) {
            continue;
        }
        if let Err(Halt::Failed) = poll_socket(socket, id, read_buffer, &mut events) {
            terminal.push(id);
        }
    }
    for id in terminal {
        close_socket(transport, id);
    }
    events
}

fn poll_socket(
    socket: &mut SharedSocket,
    id: u64,
    buffer: &mut ReadBuffer,
    events: &mut Vec<TransportEvent>,
) -> Result<(), Halt> {
    advance_handshake(socket, id, events)?;
    // Deliver completed requests before attempting a later failing write.
    poll_write_completions(socket, id, events);
    if let Some(error) = socket.write_failure.take() {
        return Err(fail(events, id, error, "write"));
    }
    write_pending_bytes(socket, id, events)?;
    poll_write_completions(socket, id, events);
    if socket.write_offset == socket.pending_write.len() {
        socket.pending_write.clear();
        socket.write_offset = 0;
        socket.raw_write = false;
    }
    finish_write_end(socket, id, events)?;
    // Sessions issued during the handshake wait for its verification.
    socket.stream.announce_sessions(id, events);
    // Writes and TLS handshakes have independent progress; application
    // bytes are consumed only while the native read request is active.
    if socket.read_demand == ReadDemand::Idle {
        return Ok(());
    }
    read_socket(socket, id, buffer, events)
}

fn fail(
    events: &mut Vec<TransportEvent>,
    socket: u64,
    error: std::io::Error,
    syscall: &'static str,
) -> Halt {
    events.push(TransportEvent::Error {
        socket,
        error,
        syscall,
    });
    Halt::Failed
}

/// An encrypted socket's handshake; its reads and writes wait until the TLS session is ready.
fn advance_handshake(
    socket: &mut SharedSocket,
    id: u64,
    events: &mut Vec<TransportEvent>,
) -> Result<(), Halt> {
    let SocketStream::Encrypted(tls) = &mut socket.stream else {
        return Ok(());
    };
    let handshake = tls.handshake();
    // The handshake writes its key log lines as it runs, ahead of its outcome.
    let lines = tls.take_keylog();
    events.extend(
        lines
            .into_iter()
            .map(|line| TransportEvent::Keylog { socket: id, line }),
    );
    match handshake {
        Ok(true) => events.push(TransportEvent::Secure { socket: id }),
        Ok(false) => {}
        Err(error) => return Err(fail(events, id, error, "read")),
    }
    if tls.ready() {
        Ok(())
    } else {
        Err(Halt::Pending)
    }
}

fn write_pending_bytes(
    socket: &mut SharedSocket,
    id: u64,
    events: &mut Vec<TransportEvent>,
) -> Result<(), Halt> {
    if socket.write_offset >= socket.pending_write.len() {
        return Ok(());
    }
    match socket
        .stream
        .write_pending(&socket.pending_write, socket.write_offset, socket.raw_write)
    {
        Ok(0) => Err(fail(
            events,
            id,
            std::io::Error::from(std::io::ErrorKind::WriteZero),
            "write",
        )),
        Ok(written) => {
            socket.write_offset += written;
            Ok(())
        }
        Err(error) if crate::io_transient::is_transient(error.kind()) => Ok(()),
        Err(error) => Err(fail(events, id, error, "write")),
    }
}

fn finish_write_end(
    socket: &mut SharedSocket,
    id: u64,
    events: &mut Vec<TransportEvent>,
) -> Result<(), Halt> {
    if !socket.end_after_write || !socket.pending_write.is_empty() {
        return Ok(());
    }
    let shutdown = if socket.raw_end_after_write {
        socket.stream.shutdown_write_raw().map(|()| true)
    } else {
        socket.stream.shutdown_write()
    };
    match shutdown {
        Ok(true) => complete_write_end(socket, events),
        Ok(false) => {}
        // A caller may half-close the original raw socket while its TLS wrapper still owns
        // the read side. If the peer closes immediately after receiving the final raw record,
        // shutdown(Write) can report ENOTCONN even though the peer has already queued a TLS
        // alert for us to read. Preserve the receive half and let the pending alert reach TLS.
        Err(error)
            if socket.raw_end_after_write && error.raw_os_error() == Some(libc::ENOTCONN) =>
        {
            complete_write_end(socket, events)
        }
        Err(error) => return Err(fail(events, id, error, "write")),
    }
    Ok(())
}

fn complete_write_end(socket: &mut SharedSocket, events: &mut Vec<TransportEvent>) {
    socket.end_after_write = false;
    socket.raw_end_after_write = false;
    socket.ends.end_write();
    if let Some(request) = socket.shutdown_request.take() {
        events.push(TransportEvent::NativeShutdownComplete { request });
    }
}

/// The outcome of reading one socket until it blocks, ends or yields a chunk.
struct ReadOutcome {
    received: Vec<u8>,
    ends: Ends,
    failure: Option<std::io::Error>,
}

fn read_available(socket: &mut SharedSocket, buffer: &mut ReadBuffer) -> ReadOutcome {
    let mut outcome = ReadOutcome {
        received: Vec::new(),
        ends: Ends::Open,
        failure: None,
    };
    while !socket.ends.read_ended() {
        let Ok(buffer) = buffer.demand_mut(());
        match socket.stream.read(buffer) {
            Ok(0) => {
                outcome.ends.end_read();
                socket.ends.end_read();
                break;
            }
            Ok(count) => {
                outcome.received.extend_from_slice(&buffer[..count]);
                socket.delivery = DeliveryPhase::ReadPending;
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                outcome.failure = Some(error);
                break;
            }
        }
    }
    outcome
}

fn read_socket(
    socket: &mut SharedSocket,
    id: u64,
    buffer: &mut ReadBuffer,
    events: &mut Vec<TransportEvent>,
) -> Result<(), Halt> {
    let outcome = read_available(socket, buffer);
    // A read processes the tickets ahead of the bytes it returns.
    socket.stream.announce_sessions(id, events);
    if !outcome.received.is_empty() {
        events.push(TransportEvent::Data {
            socket: id,
            bytes: outcome.received,
        });
    }
    if let Some(error) = outcome.failure {
        return Err(fail(events, id, error, "read"));
    }
    if outcome.ends.read_ended() {
        events.push(TransportEvent::End { socket: id });
    }
    // Guest Duplex EOF/finish owns destruction after queued bytes drain.
    // Closing here can destroy a readable before its queued data/end jobs.
    // HTTP endpoints close explicitly in their EOF projection.
    Ok(())
}
