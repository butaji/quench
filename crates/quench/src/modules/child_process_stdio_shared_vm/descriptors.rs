//! Installs normalized stdio specifications on a spawned command and reports the parent-side descriptors.
use super::*;
use crate::modules::child_process_ipc_shared_vm::{
    IpcChannel, SERIALIZATION_MODE_VARIABLE, Serialization,
};

pub(crate) struct Configured {
    pub(crate) ipc: Option<IpcChannel>,
    #[cfg(unix)]
    pub(crate) pipes: [Option<std::os::fd::OwnedFd>; STANDARD_CHANNELS],
    #[cfg(unix)]
    pub(crate) extra_pipes: Vec<(usize, std::os::fd::OwnedFd, std::os::fd::OwnedFd)>,
}

/// Parent-side pipe state gathered while the child's descriptors are installed.
#[derive(Default)]
struct PipeParts {
    #[cfg(unix)]
    pipes: [Option<std::os::fd::OwnedFd>; STANDARD_CHANNELS],
    #[cfg(unix)]
    extra_pipes: Vec<(usize, std::os::fd::OwnedFd, std::os::fd::OwnedFd)>,
    #[cfg(unix)]
    inherited_sources: Vec<(std::os::fd::OwnedFd, usize)>,
}

pub(crate) fn configure(
    command: &mut std::process::Command,
    specifications: &[Specification],
    serialization: Serialization,
) -> std::io::Result<Configured> {
    let ipc_index = specifications
        .iter()
        .position(|value| matches!(value, Specification::Ipc));
    let channel = match ipc_index {
        Some(index) => Some(ipc_channel(
            command,
            index,
            specifications.len(),
            serialization,
        )?),
        None => None,
    };
    let mut parts = PipeParts::default();
    for (index, specification) in specifications.iter().copied().enumerate() {
        if matches!(specification, Specification::Ipc) {
            continue;
        }
        if let Some(descriptor) =
            channel_descriptor(index, specification, specifications.len(), &mut parts)?
        {
            install_standard_channel(command, index, descriptor);
        }
    }
    #[cfg(unix)]
    inherit_pipe_sources(command, parts.inherited_sources);
    configure_node_channel(command, ipc_index, serialization);
    Ok(Configured {
        ipc: channel,
        #[cfg(unix)]
        pipes: parts.pipes,
        #[cfg(unix)]
        extra_pipes: parts.extra_pipes,
    })
}

/// The child-side descriptor of one channel, or `None` when it is installed by pre_exec instead.
#[cfg_attr(not(unix), allow(unused_variables))]
fn channel_descriptor(
    index: usize,
    specification: Specification,
    count: usize,
    parts: &mut PipeParts,
) -> std::io::Result<Option<Stdio>> {
    #[cfg(unix)]
    if matches!(specification, Specification::Pipe) {
        return pipe_descriptor(index, count, parts);
    }
    if index >= STANDARD_CHANNELS {
        return Ok(None);
    }
    specification.os().map(Some)
}

#[cfg(unix)]
fn pipe_descriptor(
    index: usize,
    count: usize,
    parts: &mut PipeParts,
) -> std::io::Result<Option<Stdio>> {
    use std::os::fd::{AsFd, OwnedFd};
    let (parent, child) = spawn_socket_pair()?;
    if index < STANDARD_CHANNELS {
        parts.pipes[index] = Some(parent.into());
        return Ok(Some(Stdio::from(OwnedFd::from(child))));
    }
    parent.set_nonblocking(true)?;
    let output = parent.as_fd().try_clone_to_owned()?;
    let source = duplicate_above_layout(&child, count)?;
    drop(child);
    parts.inherited_sources.push((source, index));
    parts.extra_pipes.push((index, parent.into(), output));
    Ok(None)
}

/// Duplicates a child end above the whole child descriptor layout, so no later dup2 can clobber it.
#[cfg(unix)]
fn duplicate_above_layout(
    child: &std::os::unix::net::UnixStream,
    count: usize,
) -> std::io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let source_floor =
        i32::try_from(count).map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
    let source_fd = unsafe { libc::fcntl(child.as_raw_fd(), libc::F_DUPFD_CLOEXEC, source_floor) };
    if source_fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(source_fd) })
}

/// Installs the child's descriptor for a standard channel (`index` below `STANDARD_CHANNELS`).
fn install_standard_channel(command: &mut std::process::Command, index: usize, descriptor: Stdio) {
    let setters = [
        std::process::Command::stdin::<Stdio>,
        std::process::Command::stdout::<Stdio>,
        std::process::Command::stderr::<Stdio>,
    ];
    setters[index](command, descriptor);
}

#[cfg(unix)]
/// Installs each extra descriptor in the forked child by dup2 from its source.
/// The closure owns the sources until spawn finishes; only dup2, an async-signal-safe syscall, runs there.
#[cfg(unix)]
fn inherit_pipe_sources(
    command: &mut std::process::Command,
    sources: Vec<(std::os::fd::OwnedFd, usize)>,
) {
    use std::os::{fd::AsRawFd, unix::process::CommandExt};
    if sources.is_empty() {
        return;
    }
    unsafe {
        command.pre_exec(move || {
            for (source, target) in &sources {
                let target = i32::try_from(*target)
                    .map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
                if libc::dup2(source.as_raw_fd(), target) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}

fn configure_node_channel(
    command: &mut std::process::Command,
    ipc_index: Option<usize>,
    serialization: Serialization,
) {
    // NODE_CHANNEL_FD is a child bootstrap contract, never inherited into a
    // grandchild that was spawned without its own channel. Node's JS spawn
    // adapter puts the selected IPC serialization mode into envPairs; preserve
    // it here so advanced IPC (used by cluster) reaches both processes.
    command.env_remove("NODE_CHANNEL_FD");
    command.env_remove(SERIALIZATION_MODE_VARIABLE);
    if let Some(index) = ipc_index {
        command.env("NODE_CHANNEL_FD", index.to_string());
        command.env(SERIALIZATION_MODE_VARIABLE, serialization.mode());
        // The test harness selects Quench through this environment variable
        // while embedding it in run-parallel. A fork with an explicit
        // `execPath` (including a copied Quench binary) must report the
        // executable it actually launched inside the child, rather than
        // inheriting the parent's selected path.
        if std::env::var_os("QUENCH_NODE_TEST_EXECUTABLE").is_some() {
            let executable = command.get_program().to_os_string();
            command.env("QUENCH_NODE_TEST_EXECUTABLE", executable);
        }
    }
}

#[cfg(unix)]
fn spawn_socket_pair() -> std::io::Result<(
    std::os::unix::net::UnixStream,
    std::os::unix::net::UnixStream,
)> {
    use std::os::{fd::AsRawFd, unix::net::UnixStream};
    let (parent, child) = UnixStream::pair()?;
    // Match libuv's spawned pipe endpoints, including the Linux kernel's
    // doubling of these requested socket buffer capacities.
    const SPAWN_PIPE_SOCKET_BUFFER_BYTES: libc::c_int = 64 * 1024;
    for socket in [&parent, &child] {
        for option in [libc::SO_RCVBUF, libc::SO_SNDBUF] {
            let result = unsafe {
                libc::setsockopt(
                    socket.as_raw_fd(),
                    libc::SOL_SOCKET,
                    option,
                    (&SPAWN_PIPE_SOCKET_BUFFER_BYTES as *const libc::c_int).cast(),
                    std::mem::size_of::<libc::c_int>() as libc::socklen_t,
                )
            };
            if result != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    Ok((parent, child))
}

#[cfg(unix)]
fn ipc_channel(
    command: &mut std::process::Command,
    index: usize,
    count: usize,
    serialization: Serialization,
) -> std::io::Result<IpcChannel> {
    use std::os::fd::OwnedFd;
    let (parent, child) = spawn_socket_pair()?;
    parent.set_nonblocking(true)?;
    if index < STANDARD_CHANNELS {
        install_standard_channel(command, index, Stdio::from(OwnedFd::from(child)));
    } else {
        // Move the source beyond the entire child descriptor layout, so dup2
        // cannot clobber it or collide with a standard-stream mapping.
        let source = duplicate_above_layout(&child, count)?;
        inherit_pipe_sources(command, vec![(source, index)]);
    }
    Ok(IpcChannel::new(parent, serialization))
}

#[cfg(not(unix))]
fn ipc_channel(
    _: &mut std::process::Command,
    _: usize,
    _: usize,
    _: Serialization,
) -> std::io::Result<IpcChannel> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "IPC channels are unavailable on this platform",
    ))
}
