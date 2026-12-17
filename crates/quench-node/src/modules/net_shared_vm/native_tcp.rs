//! Native TCP handle lifecycle: create, bind, listen, connect, close and receive.
use super::*;
use crate::modules::handle_state::RefState;
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::tcp_owned::TcpOwned;
use std::ops::{Deref, DerefMut};

pub(crate) fn native_tcp_create(transport: &mut Transport) -> std::io::Result<u64> {
    let socket = crate::modules::tcp_owned::TcpOwned::new()?;
    transport
        .insert_endpoint(Endpoint::NativeUnbound(NativeTcp::new(socket)))
        .map_err(std::io::Error::other)
}
pub(crate) fn native_tcp_bind(
    transport: &mut Transport,
    id: u64,
    address: SocketAddr,
    flags: u32,
) -> std::io::Result<()> {
    match transport.endpoints.get_mut(id) {
        Some(Endpoint::Listener(_) | Endpoint::Socket(_)) => {
            Err(std::io::Error::from_raw_os_error(libc::EINVAL))
        }
        Some(Endpoint::NativeUnbound(socket)) => socket.bind(address, flags),
        _ => Err(std::io::Error::from_raw_os_error(libc::EBADF)),
    }
}
pub(crate) fn native_tcp_listen(
    transport: &mut Transport,
    id: u64,
    backlog: i32,
) -> std::io::Result<()> {
    if let Some(listener) = transport.listener(id).and_then(Listener::socket) {
        // Existing descriptor remains the only socket owner on repeat listen.
        return match listener {
            ListenerSocket::Tcp(listener) => socket2::SockRef::from(listener).listen(backlog),
            #[cfg(unix)]
            _ => Err(std::io::Error::from_raw_os_error(libc::EINVAL)),
        };
    }
    let socket = transport
        .native_unbound(id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))?;
    socket.start_listening(backlog)?;
    transport
        .endpoints
        .transition(id, |endpoint| match endpoint {
            Endpoint::NativeUnbound(socket) => {
                let referenced = socket.referenced;
                let mut listener =
                    Listener::new(ListenerSocket::Tcp(socket.socket.into_listener()));
                listener.referenced = referenced;
                (Some(Endpoint::Listener(listener)), ())
            }
            other => (Some(other), ()),
        });
    Ok(())
}
/// Project the descriptor owned by the current native lifecycle state.
#[cfg(unix)]
pub(crate) fn native_tcp_fd(transport: &Transport, id: u64) -> i32 {
    use std::os::fd::AsRawFd;
    match transport.endpoints.get(id) {
        Some(Endpoint::NativeUnbound(socket)) => socket.fd(),
        Some(Endpoint::NativeConnecting(connection)) => connection.socket.fd(),
        Some(Endpoint::Listener(listener)) => match listener.socket() {
            Some(ListenerSocket::Tcp(socket)) => socket.as_raw_fd(),
            Some(ListenerSocket::Local { listener, .. }) => listener.as_raw_fd(),
            None => -libc::EBADF,
        },
        Some(Endpoint::Socket(socket)) => match socket.stream.raw() {
            RawStream::Tcp(socket) => socket.as_raw_fd(),
            RawStream::Local(socket) => socket.as_raw_fd(),
        },
        _ => -libc::EBADF,
    }
}
#[cfg(not(unix))]
pub(crate) fn native_tcp_fd(_: &Transport, _: u64) -> i32 {
    -libc::EBADF
}
pub(crate) fn native_tcp_address(transport: &Transport, id: u64) -> std::io::Result<SocketAddr> {
    match transport.endpoints.get(id) {
        Some(Endpoint::NativeUnbound(socket)) => socket.address(),
        Some(Endpoint::NativeConnecting(connection)) => connection.socket.address(),
        _ => address(transport, id).map_or_else(|| socket_address(transport, id, false), Ok),
    }
}
pub(crate) fn native_tcp_is_open(transport: &Transport, id: u64) -> bool {
    transport.endpoints.get(id).is_some()
}
pub(crate) fn native_tcp_close(transport: &mut Transport, id: u64) {
    // Removing the owner physically closes its descriptor and feeds the unified close queue.
    if let Some(endpoint) = transport.endpoints.remove(id) {
        request_socket_close(transport, id, endpoint.referenced().has_ref());
    }
}
pub(crate) fn native_tcp_reference(transport: &mut Transport, id: u64, referenced: bool) {
    if let Some(endpoint) = transport.endpoints.get_mut(id) {
        endpoint.set_referenced(RefState::from(referenced));
    } else {
        socket_reference(transport, id, referenced);
    }
}
pub(crate) fn native_tcp_has_ref(transport: &Transport, id: u64) -> bool {
    transport
        .endpoints
        .get(id)
        .map(|endpoint| endpoint.referenced().has_ref())
        .or_else(|| socket_has_ref(transport, id))
        .unwrap_or(false)
}

/// The synchronous syscall frontier precedes request construction. Queued
/// bytes stay with the caller until init hooks have completed, so reentrant
/// native writes/close observe the same submission order as libuv.
pub(crate) enum NativeWriteAdmission {
    Synchronous,
    Queued { written: usize },
}
pub(crate) fn try_native_write(
    transport: &mut Transport,
    socket: u64,
    bytes: &[u8],
) -> std::io::Result<NativeWriteAdmission> {
    let stream = transport
        .socket_mut(socket)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))?;
    ensure(matches!(&stream.stream, SocketStream::Plain(_)), || {
        std::io::Error::from_raw_os_error(libc::ENOTSUP)
    })?;
    if let Some(error) = &stream.write_failure {
        return Err(std::io::Error::from_raw_os_error(
            error.raw_os_error().unwrap_or(libc::EPIPE),
        ));
    }
    if stream.write_offset < stream.pending_write.len() {
        return Ok(NativeWriteAdmission::Queued { written: 0 });
    }
    if bytes.is_empty() {
        return Ok(NativeWriteAdmission::Synchronous);
    }
    let written = match stream.stream.write(bytes, 0) {
        Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
        Ok(written) => written,
        Err(error) if crate::io_transient::is_transient(error.kind()) => 0,
        Err(error) => return Err(error),
    };
    Ok(if written == bytes.len() {
        NativeWriteAdmission::Synchronous
    } else {
        NativeWriteAdmission::Queued { written }
    })
}
/// Admit only the remaining real bytes after the request's init hooks. This
/// revalidates the stream because an init hook may close it or queue a write.
pub(crate) fn queue_native_write(
    transport: &mut Transport,
    socket: u64,
    request: RootId,
    bytes: &[u8],
) -> std::io::Result<()> {
    let stream = transport
        .socket_mut(socket)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))?;
    if let Some(error) = &stream.write_failure {
        return Err(std::io::Error::from_raw_os_error(
            error.raw_os_error().unwrap_or(libc::EPIPE),
        ));
    }
    stream.pending_write.extend_from_slice(bytes);
    stream.completions.push_back(WriteBoundary {
        end: stream.pending_write.len(),
        owner: WriteOwner::Native(request),
    });
    Ok(())
}

/// A native TCP handle before it listens or connects: its descriptor and the reference state
/// the handle keeps until it becomes a listener or a socket.
pub(crate) struct NativeTcp {
    pub(crate) socket: TcpOwned,
    pub(crate) referenced: RefState,
}
impl NativeTcp {
    pub(crate) fn new(socket: TcpOwned) -> Self {
        Self {
            socket,
            referenced: RefState::Referenced,
        }
    }
}
impl Deref for NativeTcp {
    type Target = TcpOwned;
    fn deref(&self) -> &TcpOwned {
        &self.socket
    }
}
impl DerefMut for NativeTcp {
    fn deref_mut(&mut self) -> &mut TcpOwned {
        &mut self.socket
    }
}
pub(crate) struct NativeConnecting {
    pub(crate) socket: NativeTcp,
    pub(crate) request: RootId,
}
pub(crate) fn native_tcp_connect(
    transport: &mut Transport,
    id: u64,
    request: RootId,
    address: SocketAddr,
) -> std::io::Result<()> {
    match transport.endpoints.get_mut(id) {
        Some(Endpoint::NativeConnecting(_)) => {
            return Err(std::io::Error::from_raw_os_error(libc::EALREADY));
        }
        Some(Endpoint::NativeUnbound(socket)) => socket.start_connect(address)?,
        _ => return Err(std::io::Error::from_raw_os_error(libc::EBADF)),
    }
    transport
        .endpoints
        .transition(id, |endpoint| match endpoint {
            Endpoint::NativeUnbound(socket) => (
                Some(Endpoint::NativeConnecting(NativeConnecting {
                    socket,
                    request,
                })),
                (),
            ),
            other => (Some(other), ()),
        });
    Ok(())
}

pub(crate) fn native_shutdown_request(
    transport: &mut Transport,
    id: u64,
    request: RootId,
) -> std::io::Result<()> {
    let socket = transport
        .socket_mut(id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::ENOTCONN))?;
    if socket.end_after_write || socket.ends.write_ended() {
        return Err(std::io::Error::from_raw_os_error(libc::ENOTCONN));
    }
    socket.shutdown_request = Some(request);
    socket.end_after_write = true;
    Ok(())
}

/// libuv prepends genuine close requests to its closing-handle list. Keep
/// lifecycle metadata in that same authoritative order until completion.
pub(super) fn request_socket_close(transport: &mut Transport, id: u64, referenced: bool) {
    transport.closing_sockets.push_front((
        CloseTarget::Stream(id),
        ClosingSocket {
            referenced: RefState::from(referenced),
            phase: SocketClosePhase::Requested,
        },
    ));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseTarget {
    Stream(u64),
    Datagram(u64),
}
pub(crate) fn request_udp_close(transport: &mut Transport, id: u64, referenced: bool) {
    transport.closing_sockets.push_front((
        CloseTarget::Datagram(id),
        ClosingSocket {
            referenced: RefState::from(referenced),
            phase: SocketClosePhase::Requested,
        },
    ));
}
pub(crate) fn udp_close_reference(transport: &mut Transport, id: u64, referenced: bool) {
    if let Some((_, owner)) = transport
        .closing_sockets
        .iter_mut()
        .find(|(key, _)| *key == CloseTarget::Datagram(id))
    {
        owner.referenced = RefState::from(referenced);
    }
}
pub(crate) fn udp_close_has_ref(transport: &Transport, id: u64) -> Option<bool> {
    transport.closing_sockets.iter().find_map(|(key, owner)| {
        (*key == CloseTarget::Datagram(id)).then_some(owner.referenced.has_ref())
    })
}

/// New kernel descriptor received over SCM_RIGHTS becomes this endpoint's sole
/// physical owner. The sender's endpoint/consumer metadata is never copied.
#[cfg(unix)]
pub(crate) fn native_tcp_receive(
    transport: &mut Transport,
    id: u64,
    fd: std::os::fd::OwnedFd,
) -> std::io::Result<()> {
    let listening = is_listening_descriptor(&fd)?;
    let socket = socket2::Socket::from(fd);
    socket.set_nonblocking(true)?;
    if socket.local_addr()?.as_socket().is_none() {
        return Err(std::io::Error::from_raw_os_error(libc::EINVAL));
    }
    let received = classify_received(socket, listening)?;
    // Prepare all fallible ownership transitions before replacing the constructor
    // socket; import failure leaves the real shell closeable for retirement.
    transport
        .endpoints
        .transition(id, |endpoint| match endpoint {
            Endpoint::NativeUnbound(_) => (Some(received_endpoint(received)), Ok(())),
            other => (
                Some(other),
                Err(std::io::Error::from_raw_os_error(libc::EINVAL)),
            ),
        })
        .unwrap_or_else(|| Err(std::io::Error::from_raw_os_error(libc::EINVAL)))
}

/// Whether the received descriptor is a listening socket (`SO_ACCEPTCONN`).
#[cfg(unix)]
fn is_listening_descriptor(fd: &std::os::fd::OwnedFd) -> std::io::Result<bool> {
    use std::os::fd::AsRawFd;
    let mut accepts: libc::c_int = 0;
    let mut length = std::mem::size_of_val(&accepts) as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            fd.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_ACCEPTCONN,
            (&mut accepts as *mut libc::c_int).cast(),
            &mut length,
        )
    } < 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(accepts != 0)
}

/// What a received TCP descriptor becomes in this endpoint.
#[cfg(unix)]
enum ReceivedDescriptor {
    Listener(TcpListener),
    Stream(std::net::TcpStream),
    Bound(crate::modules::tcp_owned::TcpOwned),
}

#[cfg(unix)]
fn classify_received(
    socket: socket2::Socket,
    listening: bool,
) -> std::io::Result<ReceivedDescriptor> {
    if listening {
        Ok(ReceivedDescriptor::Listener(socket.into()))
    } else if socket.peer_addr().is_ok() {
        Ok(ReceivedDescriptor::Stream(socket.into()))
    } else {
        Ok(ReceivedDescriptor::Bound(
            crate::modules::tcp_owned::TcpOwned::from_owned_descriptor(socket.into())?,
        ))
    }
}

#[cfg(unix)]
fn received_endpoint(received: ReceivedDescriptor) -> Endpoint {
    match received {
        ReceivedDescriptor::Listener(listener) => {
            Endpoint::Listener(Listener::new(ListenerSocket::Tcp(listener)))
        }
        ReceivedDescriptor::Stream(socket) => {
            let mut stream = SharedSocket::new(
                SocketStream::Plain(RawStream::Tcp(socket)),
                ReadDemand::Idle,
                true,
            );
            stream.delivery = DeliveryPhase::Delivered;
            Endpoint::Socket(stream)
        }
        ReceivedDescriptor::Bound(socket) => Endpoint::NativeUnbound(NativeTcp::new(socket)),
    }
}
