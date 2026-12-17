use super::net_connect_error::TcpConnectFailure;
use crate::modules::node_errors_shared_vm::plain_text_coded;
use crate::{
    host::shared_vm::marked_operation,
    modules::js::{node_host, node_state},
};
use crate::handle_table::HandleTable;
use quench_stack::lazy::{Compute, Lazy};
use quench_runtime::{NativeContext, RootId, RootedError, Value};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use crate::modules::native_task_pool::{Completion, Disconnected};

pub(crate) mod encrypted;
pub(crate) mod transport_poll;

/// The bytes one socket read takes per turn: libuv's 64 KiB read buffer (`uv__read`), so a
/// stream reaches Node's throughput rather than four times as many turns.
const TCP_READ_CHUNK: usize = 64 * 1024;
type ReadBuffer = Lazy<Compute<Box<[u8]>>>;
const TCP_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

mod connection_poll;
mod delivery;
mod exports;
mod handles;
mod listen;
mod local;
mod native_tcp;
mod operations;
mod readiness;
mod socket_io;
mod tcp_socket;
mod tls;
mod types;

use connection_poll::*;
pub(crate) use delivery::*;
pub(crate) use exports::*;
pub(crate) use handles::*;
pub(crate) use listen::*;
pub(crate) use local::*;
pub(crate) use native_tcp::*;
pub(crate) use operations::*;
pub(crate) use readiness::*;
pub(crate) use socket_io::*;
pub(crate) use tcp_socket::*;
pub(crate) use tls::*;
pub(crate) use types::*;

/// TCP resources for the shared-VM projection. Protocol modules keep only
/// endpoint IDs and parsed state; this is the one owner of socket bytes and
/// OS handles for that execution path.
pub(crate) struct Transport {
    endpoints: HandleTable<Endpoint>,
    closing_sockets: VecDeque<(CloseTarget, ClosingSocket)>,
    /// Scratch shared by all sockets, materialized on the first attempted read.
    read_buffer: ReadBuffer,
    pending_events: VecDeque<TransportEvent>,
}

impl Transport {
    pub(crate) fn new() -> Self {
        Self {
            endpoints: HandleTable::new(),
            closing_sockets: VecDeque::new(),
            read_buffer: Lazy::computed(|| vec![0; TCP_READ_CHUNK].into_boxed_slice()),
            pending_events: VecDeque::new(),
        }
    }

    fn insert_endpoint(&mut self, endpoint: Endpoint) -> Result<u64, String> {
        self.endpoints
            .try_insert(endpoint)
            .ok_or_else(|| "shared TCP resource identifier space exhausted".to_owned())
    }

    fn reserve_endpoint(&mut self) -> Result<u64, String> {
        self.endpoints
            .reserve()
            .ok_or_else(|| "shared TCP resource identifier space exhausted".to_owned())
    }

    fn socket(&self, id: u64) -> Option<&SharedSocket> {
        self.endpoints.get(id).and_then(Endpoint::as_socket)
    }

    fn socket_mut(&mut self, id: u64) -> Option<&mut SharedSocket> {
        self.endpoints.get_mut(id).and_then(Endpoint::as_socket_mut)
    }

    fn listener(&self, id: u64) -> Option<&Listener> {
        self.endpoints.get(id).and_then(Endpoint::as_listener)
    }

    fn listener_mut(&mut self, id: u64) -> Option<&mut Listener> {
        self.endpoints
            .get_mut(id)
            .and_then(Endpoint::as_listener_mut)
    }

    fn connecting(&self, id: u64) -> Option<&ConnectingSocket> {
        self.endpoints.get(id).and_then(Endpoint::as_connecting)
    }

    fn connecting_mut(&mut self, id: u64) -> Option<&mut ConnectingSocket> {
        self.endpoints
            .get_mut(id)
            .and_then(Endpoint::as_connecting_mut)
    }

    fn native_unbound(&self, id: u64) -> Option<&NativeTcp> {
        self.endpoints.get(id).and_then(Endpoint::as_native_unbound)
    }
}

impl Default for Transport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport {
    /// No owned endpoint, connection, close completion or queued transport event.
    pub(crate) fn is_quiescent(&self) -> bool {
        let Self {
            endpoints,
            closing_sockets,
            read_buffer: _,
            pending_events,
        } = self;
        endpoints.is_empty() && closing_sockets.is_empty() && pending_events.is_empty()
    }
}

crate::host::startup_snapshot::snap_fields!(Transport {
    endpoints: _,
    closing_sockets: _,
    read_buffer: _,
    pending_events: _,
} quiescent_with(|transport| transport.is_quiescent(), "a TCP socket"));

#[cfg(test)]
mod tests {
    use super::Transport;
    use std::time::{Duration, Instant};

    #[cfg(unix)]
    #[test]
    fn socket_reads_demand_one_shared_buffer() {
        use super::{DeliveryPhase, Endpoint, RawStream, ReadDemand, SharedSocket, SocketStream};
        use std::io::Write;
        use std::os::unix::net::UnixStream;

        let mut transport = Transport::new();
        let (mut sender, receiver) = UnixStream::pair().unwrap();
        receiver.set_nonblocking(true).unwrap();
        let stream = SocketStream::Plain(RawStream::Local(receiver));
        let mut socket = SharedSocket::new(stream, ReadDemand::Idle, true);
        socket.delivery = DeliveryPhase::Delivered;
        let id = transport.insert_endpoint(Endpoint::Socket(socket)).unwrap();
        sender.write_all(b"a").unwrap();
        assert!(super::poll(&mut transport).is_empty());
        assert!(transport.read_buffer.peek().is_none());

        transport.socket_mut(id).unwrap().read_demand = ReadDemand::Active;
        let first = super::poll(&mut transport);
        let buffer = transport.read_buffer.peek().unwrap();
        assert_eq!(buffer.len(), super::TCP_READ_CHUNK);
        let address = buffer.as_ptr();
        transport.socket_mut(id).unwrap().delivery = DeliveryPhase::Delivered;
        sender.write_all(b"b").unwrap();
        let second = super::poll(&mut transport);
        assert_eq!(transport.read_buffer.peek().unwrap().as_ptr(), address);
        for (events, expected) in [(first, b"a"), (second, b"b")] {
            assert!(matches!(events.as_slice(),
                [super::TransportEvent::Data { socket, bytes }]
                    if *socket == id && bytes.as_slice() == expected));
        }
    }

    #[test]
    fn quiescence_keeps_unreferenced_owners_and_close_completions() {
        let mut transport = Transport::new();
        assert!(transport.is_quiescent());
        let socket = super::native_tcp_create(&mut transport).unwrap();
        super::native_tcp_reference(&mut transport, socket, false);
        assert!(!super::has_work(&transport));
        assert!(!transport.is_quiescent());

        super::native_tcp_close(&mut transport, socket);
        assert!(!transport.is_quiescent());
        assert!(super::poll(&mut transport).is_empty());
        assert!(!transport.is_quiescent());
        assert!(matches!(super::poll(&mut transport).as_slice(),
            [super::TransportEvent::CloseCompleted { socket: closed }] if *closed == socket));
        assert!(transport.is_quiescent());
    }

    /// A cross-thread completion must end the idle wait at once instead of
    /// leaving the event loop to discover it on the poll interval.
    #[test]
    fn wait_ready_returns_when_a_completion_wakes_the_thread() {
        let wake = crate::modules::napi::thread_wake().expect("wake signal");
        let notifier = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(25));
            crate::modules::napi::notify_wake(&wake);
        });
        let transport = Transport::new();
        let started = Instant::now();
        super::wait_ready(&transport, &[], None);
        let elapsed = started.elapsed();
        notifier.join().expect("notifier thread");
        assert!(
            elapsed < Duration::from_secs(1),
            "wait_ready slept {elapsed:?}"
        );
    }
}
