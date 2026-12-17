//! Event-loop readiness: polling sockets, the idle wait and the work check.
use super::*;
use std::os::fd::{AsRawFd, RawFd};

mod sockets;
use sockets::poll_sockets;

pub(crate) fn poll(transport: &mut Transport) -> Vec<TransportEvent> {
    transport.endpoints.retain(|_, endpoint| match endpoint {
        Endpoint::Listener(listener) => match listener.state {
            ListenerState::Closing => false,
            ListenerState::CloseRequested => {
                listener.state = ListenerState::Closing;
                true
            }
            ListenerState::Open(_) => true,
        },
        _ => true,
    });
    let mut events = transport.pending_events.drain(..).collect::<Vec<_>>();
    transport
        .closing_sockets
        .retain_mut(|(id, socket)| match socket.phase {
            SocketClosePhase::Closing => {
                events.push(match *id {
                    CloseTarget::Stream(socket) => TransportEvent::CloseCompleted { socket },
                    CloseTarget::Datagram(id) => TransportEvent::DatagramCloseCompleted { id },
                });
                false
            }
            SocketClosePhase::Requested => {
                socket.phase = SocketClosePhase::Closing;
                true
            }
        });
    events.extend(poll_connects(transport));
    events.extend(poll_native_connects(transport));
    events.extend(poll_accepts(transport));
    events.extend(poll_sockets(transport));
    events
}

pub(crate) fn has_work(transport: &Transport) -> bool {
    !transport.closing_sockets.is_empty() || transport.endpoints.values().any(endpoint_has_work)
}

fn endpoint_has_work(endpoint: &Endpoint) -> bool {
    match endpoint {
        Endpoint::NativeUnbound(_) => false,
        Endpoint::NativeConnecting(_) => true,
        Endpoint::Listener(listener) => match listener.state {
            ListenerState::Open(_) => listener.referenced.has_ref(),
            ListenerState::CloseRequested | ListenerState::Closing => true,
        },
        Endpoint::Connecting(socket) => {
            matches!(socket.completion, ConnectCompletion::NativeRequest(_))
        }
        Endpoint::Socket(socket) => socket_has_work(socket),
    }
}

fn socket_has_work(socket: &SharedSocket) -> bool {
    (socket.referenced.has_ref()
        && !socket.ends.read_ended()
        && socket.read_demand == ReadDemand::Active)
        || socket.write_offset < socket.pending_write.len()
        || !socket.completions.is_empty()
        || (socket.end_after_write && !socket.ends.write_ended())
}

pub(crate) fn cleanup(transport: &mut Transport) {
    transport.endpoints.clear();
    transport.closing_sockets.clear();
}

/// Wait until a watched descriptor reports (`timeout` `None`) or until `timeout`: a pending
/// connection on a listener, data or end on a socket the host reads, or room for a socket's
/// queued bytes. Completions wake it through the thread's wake descriptor, and a watched signal
/// through `process_signals_state::wake_fd`. The caller bounds the wait for sources without a
/// descriptor; with nothing to watch the wait sleeps.
pub(crate) fn wait_ready(
    transport: &Transport,
    extra: &[RawFd],
    timeout: Option<std::time::Duration>,
) {
    let mut descriptors = watched_descriptors(transport, extra);
    if descriptors.is_empty() {
        std::thread::sleep(
            timeout.unwrap_or_else(crate::modules::child_process_shared_vm::poll_interval),
        );
        return;
    }
    block_until_ready(&mut descriptors, timeout);
    crate::modules::napi::drain_wake();
}

fn watched_descriptors(transport: &Transport, extra: &[RawFd]) -> Vec<libc::pollfd> {
    let mut descriptors = transport
        .endpoints
        .values()
        .filter_map(|endpoint| match endpoint {
            Endpoint::Listener(listener) => listener
                .socket()
                .map(|l| watch(listener_fd(l), libc::POLLIN)),
            Endpoint::Socket(socket) if matches!(socket.delivery, DeliveryPhase::Delivered) => {
                let events = socket_events(socket);
                (events != 0).then(|| watch(stream_fd(&socket.stream), events))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let wakes = crate::modules::napi::wake_fd().into_iter();
    let wakes = wakes.chain(crate::modules::process_signals_state::wake_fd());
    descriptors.extend(
        extra
            .iter()
            .copied()
            .chain(wakes)
            .map(|fd| watch(fd, libc::POLLIN)),
    );
    descriptors
}

/// Whether the transport has work no descriptor reports, so the idle wait keeps its poll
/// interval: a close or connect the poll phase advances, a listener closing, and a delivered
/// socket whose TLS session or write boundaries progress without an event.
pub(crate) fn has_unwatched_work(transport: &Transport) -> bool {
    !transport.closing_sockets.is_empty()
        || transport
            .endpoints
            .values()
            .any(endpoint_has_unwatched_work)
}

fn endpoint_has_unwatched_work(endpoint: &Endpoint) -> bool {
    match endpoint {
        Endpoint::Listener(listener) => !matches!(listener.state, ListenerState::Open(_)),
        Endpoint::Connecting(socket) => {
            matches!(socket.completion, ConnectCompletion::ExternalLookup)
        }
        Endpoint::Socket(socket) => {
            matches!(socket.delivery, DeliveryPhase::Delivered) && progresses_unpolled(socket)
        }
        Endpoint::NativeUnbound(_) | Endpoint::NativeConnecting(_) => false,
    }
}

/// Whether a socket progresses with no descriptor event: a TLS session (its handshake and the
/// plaintext it buffers), write completions awaiting delivery, or a write end awaiting shutdown.
fn progresses_unpolled(socket: &SharedSocket) -> bool {
    matches!(socket.stream, SocketStream::Encrypted(_))
        || !socket.completions.is_empty()
        || (socket.end_after_write && !socket.ends.write_ended())
}

fn watch(fd: RawFd, events: libc::c_short) -> libc::pollfd {
    libc::pollfd {
        fd,
        events,
        revents: 0,
    }
}

fn listener_fd(listener: &ListenerSocket) -> RawFd {
    match listener {
        ListenerSocket::Tcp(listener) => listener.as_raw_fd(),
        #[cfg(unix)]
        ListenerSocket::Local { listener, .. } => listener.as_raw_fd(),
    }
}

fn stream_fd(stream: &SocketStream) -> RawFd {
    match stream.raw() {
        RawStream::Tcp(stream) => stream.as_raw_fd(),
        #[cfg(unix)]
        RawStream::Local(stream) => stream.as_raw_fd(),
    }
}

/// The readiness a socket's pending reads and writes wait for.
fn socket_events(socket: &SharedSocket) -> libc::c_short {
    let reads = socket.read_demand == ReadDemand::Active && !socket.ends.read_ended();
    let writes = socket.write_offset < socket.pending_write.len();
    (if reads { libc::POLLIN } else { 0 }) | (if writes { libc::POLLOUT } else { 0 })
}

/// `None` waits until a descriptor reports.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn block_until_ready(descriptors: &mut [libc::pollfd], timeout: Option<std::time::Duration>) {
    let timespec = timeout.map(|duration| libc::timespec {
        tv_sec: duration.as_secs() as libc::time_t,
        tv_nsec: libc::c_long::from(duration.subsec_nanos() as i32),
    });
    let timeout_pointer = timespec
        .as_ref()
        .map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: the descriptors are open for the duration of the call, which only writes
    // their `revents`.
    unsafe {
        libc::ppoll(
            descriptors.as_mut_ptr(),
            descriptors.len() as libc::nfds_t,
            timeout_pointer,
            std::ptr::null(),
        );
    }
}

/// `poll`'s timeout that waits without bound.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const POLL_UNBOUNDED: libc::c_int = -1;

// Darwin has no ppoll; `poll`'s millisecond timeout rounds up so a
// sub-millisecond wait never turns into a busy spin.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn block_until_ready(descriptors: &mut [libc::pollfd], timeout: Option<std::time::Duration>) {
    let millis = timeout.map_or(POLL_UNBOUNDED, |duration| {
        let millis = duration.as_millis().min(libc::c_int::MAX as u128) as libc::c_int;
        if duration.subsec_nanos() > 0 && millis == 0 {
            1
        } else {
            millis
        }
    });
    unsafe {
        libc::poll(
            descriptors.as_mut_ptr(),
            descriptors.len() as libc::nfds_t,
            millis,
        );
    }
}
