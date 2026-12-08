//! Event-loop readiness: polling sockets, the idle wait and the work check.
use super::*;
use std::os::fd::{AsRawFd, RawFd};

mod sockets;
use sockets::poll_sockets;

pub(crate) fn poll(transport: &mut Transport) -> Vec<TransportEvent> {
    transport
        .listeners
        .retain(|_, listener| match listener.state {
            ListenerState::Closing => false,
            ListenerState::CloseRequested => {
                listener.state = ListenerState::Closing;
                true
            }
            ListenerState::Open(_) => true,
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
    !transport.native_tcp_connecting.is_empty()
        || listeners_have_work(transport)
        || sockets_have_work(transport)
        || !transport.closing_sockets.is_empty()
        || transport
            .connecting
            .values()
            .any(|socket| matches!(socket.completion, ConnectCompletion::NativeRequest(_)))
}

fn listeners_have_work(transport: &Transport) -> bool {
    transport
        .listeners
        .values()
        .any(|listener| match listener.state {
            ListenerState::Open(_) => listener.referenced,
            ListenerState::CloseRequested | ListenerState::Closing => true,
        })
}

fn sockets_have_work(transport: &Transport) -> bool {
    transport.sockets.values().any(socket_has_work)
}

fn socket_has_work(socket: &SharedSocket) -> bool {
    (socket.referenced && !socket.read_ended && socket.read_demand == ReadDemand::Active)
        || socket.write_offset < socket.pending_write.len()
        || !socket.completions.is_empty()
        || (socket.end_after_write && !socket.write_ended)
}

/// Whether the transport has work that no descriptor `wait_ready` watches signals: a connection
/// or close in progress, a listener closing, a socket's queued completions, or a socket's work
/// before its delivery or past its readiness. Only such work bounds the idle wait by the poll
/// interval; an open listener and a delivered socket's reads and writes end the wait themselves.
pub(crate) fn has_unwatched_work(transport: &Transport) -> bool {
    !transport.native_tcp_connecting.is_empty()
        || !transport.closing_sockets.is_empty()
        || transport
            .connecting
            .values()
            .any(|socket| matches!(socket.completion, ConnectCompletion::NativeRequest(_)))
        || transport
            .listeners
            .values()
            .any(|listener| match listener.state {
                ListenerState::Open(_) => listener.referenced && listener.socket().is_none(),
                ListenerState::CloseRequested | ListenerState::Closing => true,
            })
        || transport.sockets.values().any(|socket| {
            let watched =
                matches!(socket.delivery, DeliveryPhase::Delivered) && socket_events(socket) != 0;
            !socket.completions.is_empty() || (socket_has_work(socket) && !watched)
        })
}

pub(crate) fn cleanup(transport: &mut Transport) {
    transport.listeners.clear();
    transport.native_tcp_connecting.clear();
    transport.native_tcp_unbound.clear();
    transport.sockets.clear();
    transport.connecting.clear();
    transport.closing_sockets.clear();
}

/// Wait up to `timeout` for the transport to have work: a pending connection on a listener,
/// data or end on a socket the host reads, or room for a socket's queued bytes. The event
/// loop's idle wait: readiness ends it at once, where a fixed sleep made every arrival wait
/// out the interval. A watched signal's arrival ends it too (`process_signals_state::wake_fd`).
/// Sources polled outside the transport (`extra`) keep the interval as their bound, and with
/// nothing to watch the wait sleeps. No `timeout` waits until a watched descriptor is ready.
pub(crate) fn wait_ready(
    transport: &Transport,
    extra: &[RawFd],
    timeout: Option<std::time::Duration>,
) {
    let mut descriptors = watched_descriptors(transport, extra);
    if descriptors.is_empty() {
        std::thread::sleep(timeout.unwrap_or_else(poll_interval));
        return;
    }
    block_until_ready(&mut descriptors, timeout);
    crate::modules::napi::drain_wake();
}

fn watched_descriptors(transport: &Transport, extra: &[RawFd]) -> Vec<libc::pollfd> {
    let mut descriptors = transport
        .listeners
        .values()
        .filter_map(Listener::socket)
        .map(|listener| watch(listener_fd(listener), libc::POLLIN))
        .collect::<Vec<_>>();
    for socket in transport
        .sockets
        .values()
        .filter(|socket| matches!(socket.delivery, DeliveryPhase::Delivered))
    {
        let events = socket_events(socket);
        if events != 0 {
            descriptors.push(watch(stream_fd(&socket.stream), events));
        }
    }
    descriptors.extend(extra.iter().map(|&fd| watch(fd, libc::POLLIN)));
    descriptors.extend(crate::modules::napi::wake_fd().map(|fd| watch(fd, libc::POLLIN)));
    descriptors
        .extend(crate::modules::process_signals_state::wake_fd().map(|fd| watch(fd, libc::POLLIN)));
    descriptors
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
    let reads = socket.read_demand == ReadDemand::Active && !socket.read_ended;
    let writes = socket.write_offset < socket.pending_write.len();
    (if reads { libc::POLLIN } else { 0 }) | (if writes { libc::POLLOUT } else { 0 })
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn block_until_ready(descriptors: &mut [libc::pollfd], duration: Option<std::time::Duration>) {
    let timeout = duration.map(|duration| libc::timespec {
        tv_sec: duration.as_secs() as libc::time_t,
        tv_nsec: libc::c_long::from(duration.subsec_nanos() as i32),
    });
    // SAFETY: the descriptors are open for the duration of the call, which only writes
    // their `revents`; a null timeout waits for readiness.
    unsafe {
        libc::ppoll(
            descriptors.as_mut_ptr(),
            descriptors.len() as libc::nfds_t,
            timeout
                .as_ref()
                .map_or(std::ptr::null(), std::ptr::from_ref),
            std::ptr::null(),
        );
    }
}

// Darwin has no ppoll; `poll`'s millisecond timeout rounds up so a
// sub-millisecond wait never turns into a busy spin.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn block_until_ready(descriptors: &mut [libc::pollfd], duration: Option<std::time::Duration>) {
    /// `poll`'s timeout that waits for readiness.
    const INFINITE: i32 = -1;
    let millis = duration.map_or(INFINITE, |duration| {
        let millis = duration.as_millis().min(i32::MAX as u128) as i32;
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

pub(crate) const fn poll_interval() -> std::time::Duration {
    std::time::Duration::from_millis(1)
}
