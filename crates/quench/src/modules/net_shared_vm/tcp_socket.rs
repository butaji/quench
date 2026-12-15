//! TCP option, read-demand and TCP-kind queries of shared sockets.
use super::*;

pub(crate) fn socket_is_tcp(transport: &Transport, id: u64) -> bool {
    transport
        .sockets
        .get(&id)
        .map(|socket| matches!(socket.stream.raw(), RawStream::Tcp(_)))
        .or_else(|| {
            transport
                .connecting
                .get(&id)
                .map(|socket| matches!(socket.protocol, SocketProtocol::Tcp))
        })
        .unwrap_or(false)
}
pub(super) fn apply_tcp_keep_alive(
    stream: &TcpStream,
    options: TcpKeepAlive,
) -> std::io::Result<()> {
    let socket = socket2::SockRef::from(stream);
    socket.set_keepalive(options.enabled)?;
    if !options.enabled {
        return Ok(());
    }
    if options.delay == 0 || options.interval == 0 || options.count == 0 {
        return Err(std::io::Error::from_raw_os_error(libc::EINVAL));
    }
    let keep_alive = socket2::TcpKeepalive::new()
        .with_time(std::time::Duration::from_secs(u64::from(options.delay)))
        .with_interval(std::time::Duration::from_secs(u64::from(options.interval)))
        .with_retries(options.count);
    socket.set_tcp_keepalive(&keep_alive)
}
pub(super) fn apply_tcp_type_of_service(stream: &TcpStream, tos: u8) -> std::io::Result<()> {
    socket2::SockRef::from(stream).set_tos_v4(u32::from(tos))
}
pub(crate) fn tcp_no_delay(
    transport: &mut Transport,
    id: u64,
    enabled: bool,
) -> std::io::Result<()> {
    if let Some(socket) = transport.connecting.get_mut(&id) {
        socket.options.no_delay = Some(enabled);
        return Ok(());
    }
    match transport.sockets.get(&id).map(|socket| socket.stream.raw()) {
        Some(RawStream::Tcp(stream)) => stream.set_nodelay(enabled),
        _ => Err(std::io::Error::from_raw_os_error(libc::EBADF)),
    }
}
pub(crate) fn tcp_keep_alive(
    transport: &mut Transport,
    id: u64,
    options: TcpKeepAlive,
) -> std::io::Result<()> {
    if let Some(socket) = transport.connecting.get_mut(&id) {
        socket.options.keep_alive = Some(options);
        return Ok(());
    }
    match transport.sockets.get(&id).map(|socket| socket.stream.raw()) {
        Some(RawStream::Tcp(stream)) => apply_tcp_keep_alive(stream, options),
        _ => Err(std::io::Error::from_raw_os_error(libc::EBADF)),
    }
}

pub(crate) fn tcp_set_type_of_service(
    transport: &mut Transport,
    id: u64,
    tos: u8,
) -> std::io::Result<()> {
    if let Some(socket) = transport.connecting.get_mut(&id) {
        socket.options.type_of_service = Some(tos);
        return Ok(());
    }
    match transport.sockets.get(&id).map(|socket| socket.stream.raw()) {
        Some(RawStream::Tcp(stream)) => apply_tcp_type_of_service(stream, tos),
        _ => Err(std::io::Error::from_raw_os_error(libc::EBADF)),
    }
}

pub(crate) fn tcp_get_type_of_service(transport: &Transport, id: u64) -> std::io::Result<u32> {
    match transport.sockets.get(&id).map(|socket| socket.stream.raw()) {
        Some(RawStream::Tcp(stream)) => socket2::SockRef::from(stream).tos_v4(),
        _ => Err(std::io::Error::from_raw_os_error(libc::EBADF)),
    }
}

pub(crate) fn start_read(transport: &mut Transport, id: u64) -> std::io::Result<()> {
    let socket = transport
        .sockets
        .get_mut(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EINVAL))?;
    if socket.ends.read_ended() {
        return Err(std::io::Error::from_raw_os_error(libc::EINVAL));
    }
    if socket.read_demand == ReadDemand::Active {
        return Err(std::io::Error::from_raw_os_error(libc::EALREADY));
    }
    socket.read_demand = ReadDemand::Active;
    Ok(())
}
pub(crate) fn stop_read(transport: &mut Transport, id: u64) {
    if let Some(socket) = transport.sockets.get_mut(&id) {
        socket.read_demand = ReadDemand::Idle;
    }
    if let Some(socket) = transport.connecting.get_mut(&id) {
        socket.read_demand = ReadDemand::Idle;
    }
}

pub(crate) fn read_active(transport: &Transport, id: u64) -> bool {
    transport
        .sockets
        .get(&id)
        .map(|socket| socket.read_demand)
        .or_else(|| {
            transport
                .connecting
                .get(&id)
                .map(|socket| socket.read_demand)
        })
        == Some(ReadDemand::Active)
}

pub(crate) fn socket_has_pending_read(transport: &Transport, id: u64) -> bool {
    transport
        .sockets
        .get(&id)
        .is_some_and(|socket| socket.stream.has_pending_read())
}

pub(crate) fn listener_is_tcp(transport: &Transport, id: u64) -> bool {
    matches!(
        transport.listeners.get(&id).and_then(Listener::socket),
        Some(ListenerSocket::Tcp(_))
    )
}
