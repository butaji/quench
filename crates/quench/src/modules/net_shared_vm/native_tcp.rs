//! Native TCP handle lifecycle: create, bind, listen, connect, close and receive.
use crate::modules::handle_state::RefState;
use crate::modules::tcp_owned::TcpOwned;
use super::*;
use std::ops::{Deref, DerefMut};

pub(crate) fn native_tcp_create(transport: &mut Transport) -> std::io::Result<u64> {
    let socket = crate::modules::tcp_owned::TcpOwned::new()?;
    let id = transport.id().map_err(std::io::Error::other)?;
    transport.native_tcp_unbound.insert(id, NativeTcp::new(socket));
    Ok(id)
}
pub(crate) fn native_tcp_bind(
    transport: &mut Transport,
    id: u64,
    address: SocketAddr,
    flags: u32,
) -> std::io::Result<()> {
    if transport.listeners.contains_key(&id) || transport.sockets.contains_key(&id) {
        return Err(std::io::Error::from_raw_os_error(libc::EINVAL));
    }
    transport
        .native_tcp_unbound
        .get_mut(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))?
        .bind(address, flags)
}
pub(crate) fn native_tcp_listen(
    transport: &mut Transport,
    id: u64,
    backlog: i32,
) -> std::io::Result<()> {
    if let Some(listener) = transport.listeners.get(&id).and_then(Listener::socket) {
        // Existing descriptor remains the only socket owner on repeat listen.
        return match listener {
            ListenerSocket::Tcp(listener) => socket2::SockRef::from(listener).listen(backlog),
            #[cfg(unix)]
            _ => Err(std::io::Error::from_raw_os_error(libc::EINVAL)),
        };
    }
    let socket = transport
        .native_tcp_unbound
        .get(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))?;
    socket.start_listening(backlog)?;
    let socket = transport
        .native_tcp_unbound
        .remove(&id)
        .expect("validated live socket");
    let referenced = socket.referenced.has_ref();
    let mut listener = Listener::new(ListenerSocket::Tcp(socket.socket.into_listener()));
    listener.referenced = RefState::from(referenced);
    transport.listeners.insert(id, listener);
    Ok(())
}
/// Project the descriptor owned by the current native lifecycle state.
#[cfg(unix)]
pub(crate) fn native_tcp_fd(transport: &Transport, id: u64) -> i32 {
    use std::os::fd::AsRawFd;
    if let Some(socket) = transport.native_tcp_unbound.get(&id) {
        return socket.fd();
    }
    if let Some(socket) = transport.native_tcp_connecting.get(&id) {
        return socket.socket.fd();
    }
    if let Some(listener) = transport.listeners.get(&id).and_then(Listener::socket) {
        return match listener {
            ListenerSocket::Tcp(socket) => socket.as_raw_fd(),
            ListenerSocket::Local { listener, .. } => listener.as_raw_fd(),
        };
    }
    if let Some(socket) = transport.sockets.get(&id) {
        return match socket.stream.raw() {
            RawStream::Tcp(socket) => socket.as_raw_fd(),
            RawStream::Local(socket) => socket.as_raw_fd(),
        };
    }
    -libc::EBADF
}
#[cfg(not(unix))]
pub(crate) fn native_tcp_fd(_: &Transport, _: u64) -> i32 {
    -libc::EBADF
}
pub(crate) fn native_tcp_address(transport: &Transport, id: u64) -> std::io::Result<SocketAddr> {
    if let Some(socket) = transport.native_tcp_unbound.get(&id) {
        return socket.address();
    }
    if let Some(connection) = transport.native_tcp_connecting.get(&id) {
        return connection.socket.address();
    }
    if let Some(address) = address(transport, id) {
        return Ok(address);
    }
    socket_address(transport, id, false)
}
pub(crate) fn native_tcp_is_open(transport: &Transport, id: u64) -> bool {
    transport.native_tcp_connecting.contains_key(&id)
        || transport.native_tcp_unbound.contains_key(&id)
        || transport.listeners.contains_key(&id)
        || socket_is_open(transport, id)
}
pub(crate) fn native_tcp_close(transport: &mut Transport, id: u64) {
    // Removing the pre-listen/listener owner physically closes its descriptor.
    // Reuse the same close completion machine as connected endpoints.
    let referenced = transport
        .native_tcp_unbound
        .remove(&id)
        .map(|socket| socket.referenced.has_ref())
        .or_else(|| {
            transport
                .native_tcp_connecting
                .remove(&id)
                .map(|connection| connection.socket.referenced.has_ref())
        })
        .or_else(|| {
            transport
                .listeners
                .remove(&id)
                .map(|listener| listener.referenced.has_ref())
        });
    if let Some(referenced) = referenced {
        request_socket_close(transport, id, referenced);
    } else {
        close_socket(transport, id);
    }
}
pub(crate) fn native_tcp_reference(transport: &mut Transport, id: u64, referenced: bool) {
    if let Some(socket) = transport.native_tcp_unbound.get_mut(&id) {
        socket.referenced = RefState::from(referenced);
    } else if let Some(connection) = transport.native_tcp_connecting.get_mut(&id) {
        connection.socket.referenced = RefState::from(referenced);
    } else if transport.listeners.contains_key(&id) {
        listener_reference(transport, id, referenced);
    } else {
        socket_reference(transport, id, referenced);
    }
}
pub(crate) fn native_tcp_has_ref(transport: &Transport, id: u64) -> bool {
    transport
        .native_tcp_unbound
        .get(&id)
        .map(|socket| socket.referenced.has_ref())
        .or_else(|| {
            transport
                .native_tcp_connecting
                .get(&id)
                .map(|connection| connection.socket.referenced.has_ref())
        })
        .or_else(|| listener_has_ref(transport, id))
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
        .sockets
        .get_mut(&socket)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))?;
    if !matches!(&stream.stream, SocketStream::Plain(_)) {
        return Err(std::io::Error::from_raw_os_error(libc::ENOTSUP));
    }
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
        .sockets
        .get_mut(&socket)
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
    if transport.native_tcp_connecting.contains_key(&id) {
        return Err(std::io::Error::from_raw_os_error(libc::EALREADY));
    }
    let socket = transport
        .native_tcp_unbound
        .get_mut(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))?;
    socket.start_connect(address)?;
    let socket = transport
        .native_tcp_unbound
        .remove(&id)
        .expect("submitted native connect owns socket");
    transport
        .native_tcp_connecting
        .insert(id, NativeConnecting { socket, request });
    Ok(())
}

pub(crate) fn native_shutdown_request(
    transport: &mut Transport,
    id: u64,
    request: RootId,
) -> std::io::Result<()> {
    let socket = transport
        .sockets
        .get_mut(&id)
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
    transport
        .closing_sockets
        .iter()
        .find_map(|(key, owner)| {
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
        .native_tcp_unbound
        .remove(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EINVAL))?;
    install_received(transport, id, received);
    Ok(())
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
fn install_received(transport: &mut Transport, id: u64, received: ReceivedDescriptor) {
    match received {
        ReceivedDescriptor::Listener(listener) => {
            transport
                .listeners
                .insert(id, Listener::new(ListenerSocket::Tcp(listener)));
        }
        ReceivedDescriptor::Stream(socket) => {
            let mut stream = SharedSocket::new(
                SocketStream::Plain(RawStream::Tcp(socket)),
                ReadDemand::Idle,
                true,
            );
            stream.delivery = DeliveryPhase::Delivered;
            transport.sockets.insert(id, stream);
        }
        ReceivedDescriptor::Bound(socket) => {
            transport.native_tcp_unbound.insert(id, NativeTcp::new(socket));
        }
    }
}
