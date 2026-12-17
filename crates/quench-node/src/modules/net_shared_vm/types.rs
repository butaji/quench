//! Socket, listener and transport-event types of the shared TCP projection.
use super::*;
use crate::modules::handle_state::{Ends, RefState};

pub(crate) enum RawStream {
    Tcp(TcpStream),
    #[cfg(unix)]
    Local(UnixStream),
}
impl RawStream {
    pub(super) fn has_pending_read(&self) -> bool {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let fd = match self {
                Self::Tcp(stream) => stream.as_raw_fd(),
                #[cfg(unix)]
                Self::Local(stream) => stream.as_raw_fd(),
            };
            let mut byte = 0u8;
            // SAFETY: recv with MSG_PEEK does not mutate the socket buffer;
            // the one-byte output is valid for the duration of the call.
            let result = unsafe {
                libc::recv(
                    fd,
                    (&mut byte as *mut u8).cast(),
                    1,
                    libc::MSG_PEEK | libc::MSG_DONTWAIT,
                )
            };
            result > 0
        }
        #[cfg(not(unix))]
        {
            false
        }
    }
    pub(super) fn set_nonblocking(&self, enabled: bool) -> std::io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.set_nonblocking(enabled),
            #[cfg(unix)]
            Self::Local(stream) => stream.set_nonblocking(enabled),
        }
    }
    pub(super) fn shutdown(&self, direction: std::net::Shutdown) -> std::io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.shutdown(direction),
            #[cfg(unix)]
            Self::Local(stream) => stream.shutdown(direction),
        }
    }
}
impl Read for RawStream {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.read(bytes),
            #[cfg(unix)]
            Self::Local(stream) => stream.read(bytes),
        }
    }
}
impl Write for RawStream {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.write(bytes),
            #[cfg(unix)]
            Self::Local(stream) => stream.write(bytes),
        }
    }
    fn write_vectored(&mut self, parts: &[std::io::IoSlice<'_>]) -> std::io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.write_vectored(parts),
            #[cfg(unix)]
            Self::Local(stream) => stream.write_vectored(parts),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.flush(),
            #[cfg(unix)]
            Self::Local(stream) => stream.flush(),
        }
    }
}

pub(crate) enum SocketStream {
    Plain(RawStream),
    Encrypted(Box<dyn encrypted::Encrypted + Send>),
}
impl SocketStream {
    pub(super) fn raw(&self) -> &RawStream {
        match self {
            Self::Plain(raw) => raw,
            Self::Encrypted(tls) => tls.raw(),
        }
    }
    pub(super) fn set_nonblocking(&self, enabled: bool) -> std::io::Result<()> {
        self.raw().set_nonblocking(enabled)
    }
    pub(super) fn has_pending_read(&self) -> bool {
        self.raw().has_pending_read()
    }
    pub(super) fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(raw) => raw.read(bytes),
            Self::Encrypted(tls) => tls.read(bytes),
        }
    }
    pub(super) fn write(&mut self, bytes: &[u8], offset: usize) -> std::io::Result<usize> {
        match self {
            Self::Plain(raw) => raw.write(&bytes[offset..]),
            Self::Encrypted(tls) => tls.write(bytes, offset),
        }
    }
    pub(super) fn write_raw(&mut self, bytes: &[u8], offset: usize) -> std::io::Result<usize> {
        match self {
            Self::Plain(raw) => raw.write(&bytes[offset..]),
            Self::Encrypted(tls) => tls.write_raw(&bytes[offset..]),
        }
    }
    pub(super) fn write_pending(
        &mut self,
        bytes: &[u8],
        offset: usize,
        raw: bool,
    ) -> std::io::Result<usize> {
        if raw {
            self.write_raw(bytes, offset)
        } else {
            self.write(bytes, offset)
        }
    }
    pub(super) fn shutdown_write(&mut self) -> std::io::Result<bool> {
        match self {
            Self::Plain(raw) => {
                raw.shutdown(std::net::Shutdown::Write)?;
                Ok(true)
            }
            Self::Encrypted(tls) => tls.shutdown_write(),
        }
    }
    pub(super) fn shutdown_write_raw(&self) -> std::io::Result<()> {
        self.raw().shutdown(std::net::Shutdown::Write)
    }
    /// Announce the TLS sessions the peer issued, as `session` events of `socket`.
    pub(super) fn announce_sessions(&self, socket: u64, events: &mut Vec<TransportEvent>) {
        if let Self::Encrypted(tls) = self {
            let sessions = tls.take_sessions();
            events.extend(
                sessions
                    .into_iter()
                    .map(|session| TransportEvent::Session { socket, session }),
            );
        }
    }
}

pub(crate) enum ListenerSocket {
    Tcp(TcpListener),
    #[cfg(unix)]
    Local {
        listener: UnixListener,
        path: Option<std::path::PathBuf>,
        display: String,
    },
}
impl ListenerSocket {
    pub(super) fn accept(&self) -> std::io::Result<SocketStream> {
        match self {
            Self::Tcp(listener) => listener
                .accept()
                .map(|(stream, _)| SocketStream::Plain(RawStream::Tcp(stream))),
            #[cfg(unix)]
            Self::Local { listener, .. } => listener
                .accept()
                .map(|(stream, _)| SocketStream::Plain(RawStream::Local(stream))),
        }
    }
}
impl Drop for ListenerSocket {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Self::Local {
            path: Some(path), ..
        } = self
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

// The reference bit belongs to the physical listener, independently of the
// public Server object and accepted sockets. Closing retains handle queries
// through callback dispatch, then releases them on the next native poll.
pub(crate) struct Listener {
    pub(crate) state: ListenerState,
    pub(crate) referenced: RefState,
}
pub(crate) enum ListenerState {
    Open(ListenerSocket),
    CloseRequested,
    Closing,
}
impl Listener {
    pub(super) fn new(socket: ListenerSocket) -> Self {
        Self {
            state: ListenerState::Open(socket),
            referenced: RefState::Referenced,
        }
    }
    pub(super) fn socket(&self) -> Option<&ListenerSocket> {
        match &self.state {
            ListenerState::Open(socket) => Some(socket),
            ListenerState::CloseRequested
            | ListenerState::Closing => None,
        }
    }
}

pub(crate) enum ConnectFailure {
    Tcp(TcpConnectFailure),
    #[cfg(unix)]
    Local {
        error: std::io::Error,
        path: String,
    },
}

// The reference bit transfers with the socket between disjoint lifecycle maps.
pub(crate) struct ConnectingSocket {
    pub(crate) completion: ConnectCompletion,
    pub(crate) referenced: RefState,
    pub(crate) protocol: SocketProtocol,
    pub(crate) options: TcpOptions,
    pub(crate) read_demand: ReadDemand,
    pub(crate) pending_write: Vec<u8>,
}
#[derive(Clone, Copy)]
pub(crate) enum SocketProtocol {
    Tcp,
    Local,
}
#[derive(Default)]
pub(crate) struct TcpOptions {
    pub(crate) no_delay: Option<bool>,
    pub(crate) keep_alive: Option<TcpKeepAlive>,
    pub(crate) type_of_service: Option<u8>,
}
#[derive(Clone, Copy)]
pub(crate) struct TcpKeepAlive {
    pub(crate) enabled: bool,
    pub(crate) delay: u32,
    pub(crate) interval: u32,
    pub(crate) count: u32,
}
pub(crate) enum ConnectCompletion {
    ExternalLookup,
    NativeRequest(Completion<Result<SocketStream, ConnectFailure>>),
}
pub(crate) struct ClosingSocket {
    pub(crate) referenced: RefState,
    pub(crate) phase: SocketClosePhase,
}
pub(crate) enum SocketClosePhase {
    Requested,
    Closing,
}

pub(crate) enum DeliveryPhase {
    Pending,
    DeliveringConnection,
    Delivered,
    ReadPending,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadDemand {
    Idle,
    Active,
}

pub(crate) struct SharedSocket {
    pub(crate) stream: SocketStream,
    pub(crate) read_demand: ReadDemand,
    pub(crate) delivery: DeliveryPhase,
    pub(crate) referenced: RefState,
    pub(crate) pending_write: Vec<u8>,
    pub(crate) write_failure: Option<std::io::Error>,
    pub(crate) write_offset: usize,
    pub(crate) completions: VecDeque<WriteBoundary>,
    pub(crate) end_after_write: bool,
    pub(crate) raw_write: bool,
    pub(crate) raw_end_after_write: bool,
    pub(crate) ends: Ends,
    pub(crate) shutdown_request: Option<RootId>,
}

impl SharedSocket {
    pub(super) fn new(stream: SocketStream, read_demand: ReadDemand, referenced: bool) -> Self {
        Self {
            stream,
            read_demand,
            delivery: DeliveryPhase::Pending,
            referenced: RefState::from(referenced),
            pending_write: Vec::new(),
            write_failure: None,
            write_offset: 0,
            completions: VecDeque::new(),
            end_after_write: false,
            raw_write: false,
            raw_end_after_write: false,
            ends: Ends::Open,
            shutdown_request: None,
        }
    }
}

pub(crate) struct WriteBoundary {
    pub(crate) end: usize,
    pub(crate) owner: WriteOwner,
}
pub(crate) enum WriteOwner {
    Guest,
    Native(RootId),
}

pub(crate) enum TransportEvent {
    Accepted {
        listener: u64,
        socket: u64,
    },
    Connected {
        socket: u64,
    },
    Secure {
        socket: u64,
    },
    /// A TLS session (DER) the peer issued to a verified client.
    Session {
        socket: u64,
        session: Vec<u8>,
    },
    /// An NSS key log line of a TLS socket that listens for them.
    Keylog {
        socket: u64,
        line: Vec<u8>,
    },
    WriteComplete {
        socket: u64,
    },
    NativeWriteComplete {
        request: RootId,
    },
    NativeConnectComplete {
        request: RootId,
        status: i32,
    },
    NativeShutdownComplete {
        request: RootId,
    },
    ConnectError {
        socket: u64,
        failure: TcpConnectFailure,
    },
    #[cfg(unix)]
    LocalConnectError {
        socket: u64,
        error: std::io::Error,
        path: String,
    },
    Data {
        socket: u64,
        bytes: Vec<u8>,
    },
    End {
        socket: u64,
    },
    DatagramCloseCompleted {
        id: u64,
    },
    CloseCompleted {
        socket: u64,
    },
    Error {
        socket: u64,
        error: std::io::Error,
        syscall: &'static str,
    },
}

/// Exclusive lifecycle state of one shared TCP/Unix transport endpoint.
pub(crate) enum Endpoint {
    NativeUnbound(NativeTcp),
    NativeConnecting(NativeConnecting),
    Listener(Listener),
    Connecting(ConnectingSocket),
    Socket(SharedSocket),
}

impl Endpoint {
    pub(super) fn referenced(&self) -> RefState {
        match self {
            Self::NativeUnbound(s) => s.referenced,
            Self::NativeConnecting(s) => s.socket.referenced,
            Self::Listener(s) => s.referenced,
            Self::Connecting(s) => s.referenced,
            Self::Socket(s) => s.referenced,
        }
    }

    pub(super) fn set_referenced(&mut self, referenced: RefState) {
        match self {
            Self::NativeUnbound(s) => s.referenced = referenced,
            Self::NativeConnecting(s) => s.socket.referenced = referenced,
            Self::Listener(s) => s.referenced = referenced,
            Self::Connecting(s) => s.referenced = referenced,
            Self::Socket(s) => s.referenced = referenced,
        }
    }

    pub(super) fn as_socket(&self) -> Option<&SharedSocket> {
        match self {
            Self::Socket(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn as_socket_mut(&mut self) -> Option<&mut SharedSocket> {
        match self {
            Self::Socket(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn as_listener(&self) -> Option<&Listener> {
        match self {
            Self::Listener(l) => Some(l),
            _ => None,
        }
    }

    pub(super) fn as_listener_mut(&mut self) -> Option<&mut Listener> {
        match self {
            Self::Listener(l) => Some(l),
            _ => None,
        }
    }

    pub(super) fn as_connecting(&self) -> Option<&ConnectingSocket> {
        match self {
            Self::Connecting(c) => Some(c),
            _ => None,
        }
    }

    pub(super) fn as_connecting_mut(&mut self) -> Option<&mut ConnectingSocket> {
        match self {
            Self::Connecting(c) => Some(c),
            _ => None,
        }
    }

    pub(super) fn as_native_unbound(&self) -> Option<&NativeTcp> {
        match self {
            Self::NativeUnbound(s) => Some(s),
            _ => None,
        }
    }
}

