//! Unix domain socket paths: listen, connect and the path lifecycle.
use crate::modules::handle_state::RefState;
use super::*;

#[cfg(unix)]
pub(super) fn listen_local(
    transport: &mut Transport,
    path: std::path::PathBuf,
    display: String,
    cleanup_path: Option<std::path::PathBuf>,
    backlog: i32,
) -> std::io::Result<u64> {
    let (socket, unlink) = bind_local_address(&path, &display, cleanup_path)?;
    use std::os::fd::AsRawFd;
    if unsafe { libc::listen(socket.as_raw_fd(), backlog) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let socket = ListenerSocket::Local {
        listener: socket,
        path: unlink,
        display,
    };
    if let ListenerSocket::Local { listener, .. } = &socket {
        listener.set_nonblocking(true)?;
    }
    transport
        .insert_endpoint(Endpoint::Listener(Listener::new(socket)))
        .map_err(std::io::Error::other)
}
#[cfg(unix)]
fn spawn_local_connect(
    id: u64,
    path: std::io::Result<std::path::PathBuf>,
    display: String,
) -> std::io::Result<Completion<Result<SocketStream, ConnectFailure>>> {
    let (sender, receiver) = Completion::channel();
    let wake = crate::modules::napi::thread_wake().ok();
    std::thread::Builder::new()
        .name(format!("quench-local-{id}"))
        .spawn(move || {
            let result = path
                .and_then(|path| connect_local_address(&path, &display))
                .and_then(|stream| {
                    stream.set_nonblocking(true)?;
                    Ok(SocketStream::Plain(RawStream::Local(stream)))
                });
            let _ = sender.send(result.map_err(|error| ConnectFailure::Local {
                error,
                path: display,
            }));
            if let Some(wake) = &wake {
                crate::modules::napi::notify_wake(wake);
            }
        })?;
    Ok(receiver)
}
#[cfg(unix)]
pub(super) fn connect_local(
    transport: &mut Transport,
    path: std::io::Result<std::path::PathBuf>,
    display: String,
) -> Result<u64, String> {
    let id = transport.reserve_endpoint()?;
    let receiver = match spawn_local_connect(id, path, display) {
        Ok(receiver) => receiver,
        Err(error) => {
            transport.endpoints.cancel_reserved(id);
            return Err(error.to_string());
        }
    };
    transport.endpoints.insert_reserved(
        id,
        Endpoint::Connecting(ConnectingSocket {
            completion: ConnectCompletion::NativeRequest(receiver),
            referenced: RefState::Referenced,
            protocol: SocketProtocol::Local,
            options: TcpOptions::default(),
            read_demand: ReadDemand::Active,
            pending_write: Vec::new(),
        }),
    );
    Ok(id)
}
pub(crate) fn listener_path(transport: &Transport, id: u64) -> Option<&str> {
    match transport.listener(id)?.socket()? {
        #[cfg(unix)]
        ListenerSocket::Local { display, .. } => Some(display),
        _ => None,
    }
}

#[cfg(unix)]
pub(super) fn validate_local_path(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    // libuv UV_PIPE_NO_TRUNCATE rejects paths which do not fit sockaddr_un.
    let address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() >= address.sun_path.len() || bytes.contains(&0) {
        return Err(std::io::Error::from_raw_os_error(libc::EINVAL));
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn bind_local_address(
    path: &std::path::Path,
    _display: &str,
    cleanup_path: Option<std::path::PathBuf>,
) -> std::io::Result<(UnixListener, Option<std::path::PathBuf>)> {
    #[cfg(target_os = "linux")]
    if let Some(name) = _display.strip_prefix('\0') {
        use std::os::linux::net::SocketAddrExt;
        let address = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes())
            .map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
        return UnixListener::bind_addr(&address).map(|listener| (listener, None));
    }
    validate_local_path(path)?;
    UnixListener::bind(path).map(|listener| (listener, cleanup_path))
}
#[cfg(unix)]
pub(super) fn connect_local_address(
    path: &std::path::Path,
    _display: &str,
) -> std::io::Result<UnixStream> {
    #[cfg(target_os = "linux")]
    if let Some(name) = _display.strip_prefix('\0') {
        use std::os::linux::net::SocketAddrExt;
        let address = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes())
            .map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
        return UnixStream::connect_addr(&address);
    }
    validate_local_path(path)?;
    UnixStream::connect(path)
}

#[cfg(unix)]
pub(super) fn resolve_local_path(
    cwd: &crate::modules::process_state::ProcessCwd,
    path: &str,
) -> std::io::Result<std::path::PathBuf> {
    let path = std::path::Path::new(path);
    if path.is_absolute()
        || path.as_os_str().is_empty()
        || path.as_os_str().as_encoded_bytes().first() == Some(&0)
    {
        return Ok(path.to_owned());
    }
    // ProcessCwd is virtual, so the host process cwd may differ from the cwd
    // observed by Node. Resolve through its retained directory descriptor; on
    // Linux this produces a short /proc/self/fd path and preserves directory
    // identity if the directory is renamed. Keep the original relative path
    // when the resolved host path cannot fit sockaddr_un, since some valid
    // relative socket names are shorter than their absolute form.
    let resolved = cwd.resolve_io_path(path);
    let address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    if resolved.as_os_str().as_encoded_bytes().len() < address.sun_path.len() {
        return Ok(resolved);
    }
    // The relative name itself may still fit sockaddr_un.
    Ok(path.to_owned())
}

#[cfg(unix)]
pub(super) fn cleanup_local_path(
    cwd: &crate::modules::process_state::ProcessCwd,
    path: &str,
) -> std::io::Result<Option<std::path::PathBuf>> {
    let path = std::path::Path::new(path);
    if path.as_os_str().as_encoded_bytes().first() == Some(&0) {
        return Ok(None);
    }
    if path.is_absolute() {
        return Ok(Some(path.to_owned()));
    }
    cwd.current_path()
        .map(|directory| Some(directory.join(path)))
}
