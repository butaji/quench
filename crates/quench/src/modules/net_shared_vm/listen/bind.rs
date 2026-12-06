//! Listener socket creation: close-on-exec, address reuse and the port-reuse option.
use super::*;

pub(super) fn bind_listener(
    address: SocketAddr,
    reuse_port: bool,
    backlog: i32,
) -> std::io::Result<TcpListener> {
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "aix"
    )))]
    if reuse_port {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "TCP reusePort is unsupported on this platform",
        ));
    }
    let socket = socket2::Socket::new(
        socket2::Domain::for_address(address),
        socket2::Type::STREAM,
        Some(socket2::Protocol::TCP),
    )?;
    #[cfg(unix)]
    set_close_on_exec(&socket)?;
    // libuv enables address reuse for Unix TCP listeners and keeps
    // SO_REUSEADDR disabled for Windows TCP binds.
    #[cfg(unix)]
    socket.set_reuse_address(true)?;
    if reuse_port {
        enable_reuse_port(&socket)?;
    }
    socket.bind(&address.into())?;
    socket.listen(backlog)?;
    Ok(socket.into())
}

/// Node listeners are close-on-exec: `process.execve()` must release a listening port.
#[cfg(unix)]
fn set_close_on_exec(socket: &socket2::Socket) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let fd = socket.as_raw_fd();
    let descriptor_flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if descriptor_flags < 0
        || unsafe { libc::fcntl(fd, libc::F_SETFD, descriptor_flags | libc::FD_CLOEXEC) } < 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "aix"
))]
fn enable_reuse_port(socket: &socket2::Socket) -> std::io::Result<()> {
    #[cfg(target_os = "freebsd")]
    socket.set_reuse_port_lb(true)?;
    #[cfg(not(target_os = "freebsd"))]
    socket.set_reuse_port(true)?;
    Ok(())
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "aix"
)))]
fn enable_reuse_port(_: &socket2::Socket) -> std::io::Result<()> {
    Ok(())
}
