//! Pipe endpoints: the `Pipe` constructor, adopting and opening descriptors, binding a socket
//! path, the read state and reference, and the descriptor and queue queries.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::handle_state::{Liveness, RefState};
use super::{err, id, Entry};
use crate::modules::ipc_pipe::Pipe;
use crate::modules::js::{node_state, Context};
use crate::modules::native_async_wrap::{Provider, Resource};
use quench_runtime::{RootId, RootedError, Value};
use std::{
    os::fd::{AsRawFd, FromRawFd},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
};

/// `new Pipe(type)`: registers the endpoint and announces it to async hooks.
pub(crate) fn construct(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::native_async_wrap::require_construct(c)?;
    check_pipe_kind(c, args)?;
    let id = register_endpoint(c, receiver)?;
    let no = c.boolean(false);
    install_members(
        c,
        receiver,
        &[Member::Data(Key::Name("reading"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[no],
    )?;
    let null = c.null();
    install_members(
        c,
        receiver,
        &[Member::Data(Key::Name("pendingHandle"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[null],
    )?;
    crate::modules::async_hooks_shared_vm::emit_init(c, receiver, "PIPEWRAP", id)?;
    Ok(receiver)
}

/// The pipe type argument: `SOCKET`, `SERVER` or `IPC`.
fn check_pipe_kind(c: &mut Context<'_>, args: &[RootId]) -> Result<(), RootedError> {
    let kind = args
        .first()
        .and_then(|r| c.rooted_value(*r))
        .and_then(Value::as_number);
    if matches!(kind, Some(0.0 | 1.0 | 2.0)) {
        return Ok(());
    }
    Err(err(c, "Invalid pipe type")?)
}

/// Registers a new endpoint for `receiver`: its async context, owner and identity.
fn register_endpoint(c: &mut Context<'_>, receiver: RootId) -> Result<u64, RootedError> {
    let shared = node_state(c);
    let id = crate::modules::async_hooks_shared_vm::create_context(&shared);
    let owner = c.retain(receiver)?;
    let weak = c.host_weak_root(receiver)?;
    let mut state = shared.borrow_mut();
    state.native.pipe.identities.push((weak, id));
    state.native.pipe.entries.insert(
        id,
        Entry {
            owner,
            resource: Resource {
                id,
                provider: Provider::Pipe,
            },
            pipe: None,
            bound_listener: None,
            bound_path: None,
            referenced: RefState::Referenced,
            liveness: Liveness::Open,
        },
    );
    Ok(id)
}

pub(crate) fn adopt(
    c: &mut Context<'_>,
    receiver: RootId,
    socket: UnixStream,
) -> Result<(), RootedError> {
    let id = id(c, receiver)?;
    let mut pipe = Pipe::new(socket).map_err(|e| RootedError::host(e.to_string()))?;
    let shared = node_state(c);
    let mut state = shared.borrow_mut();
    let entry = state
        .native
        .pipe
        .entries
        .get_mut(&id)
        .ok_or_else(|| RootedError::host("Pipe detached"))?;
    if entry.pipe.is_some() {
        return Err(RootedError::host("Pipe already owns transport"));
    }
    pipe.reference(entry.referenced.has_ref());
    entry.pipe = Some(pipe);
    Ok(())
}

pub(crate) fn open(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let endpoint = id(c, receiver)?;
    if node_state(c)
        .borrow()
        .native
        .pipe
        .entries
        .get(&endpoint)
        .is_some_and(|e| e.pipe.is_some())
    {
        return Ok(c.number(-f64::from(libc::EBUSY)));
    }
    let input = args.first().copied().unwrap_or_else(|| c.undefined());
    let fd = c.to_number(input)? as i32;
    if crate::modules::fd_handle_type::guess(fd) != crate::modules::fd_handle_type::Kind::Pipe {
        return Ok(c.number(-f64::from(libc::EINVAL)));
    }
    let socket = crate::modules::child_process_ipc_shared_vm::take_socket(c, fd)
        .unwrap_or_else(|| unsafe { UnixStream::from_raw_fd(fd) });
    match adopt(c, receiver, socket) {
        Ok(()) => Ok(c.number(0.0)),
        Err(e) => Err(e),
    }
}

pub(crate) fn bind(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let endpoint = id(c, receiver)?;
    let path_root = args.first().copied().unwrap_or_else(|| c.undefined());
    let path = c
        .string_text(path_root)?
        .ok_or_else(|| RootedError::host("Pipe.bind path must be a string"))?;
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(error) => {
            return Ok(c.number(-error.raw_os_error().unwrap_or(libc::EIO) as f64));
        }
    };
    if let Err(error) = listener.set_nonblocking(true) {
        let _ = std::fs::remove_file(&path);
        return Ok(c.number(-error.raw_os_error().unwrap_or(libc::EIO) as f64));
    }
    let shared = node_state(c);
    let mut state = shared.borrow_mut();
    let Some(entry) = state.native.pipe.entries.get_mut(&endpoint) else {
        drop(listener);
        let _ = std::fs::remove_file(&path);
        return Err(RootedError::host("Pipe owner closed"));
    };
    if entry.bound_listener.is_some() || entry.pipe.is_some() {
        drop(listener);
        let _ = std::fs::remove_file(&path);
        return Ok(c.number(-libc::EBUSY as f64));
    }
    entry.bound_listener = Some(listener);
    entry.bound_path = Some(PathBuf::from(path));
    Ok(c.number(0.0))
}

fn change_read(c: &mut Context<'_>, receiver: RootId, start: bool) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let shared = node_state(c);
    let result = {
        let mut state = shared.borrow_mut();
        state
            .native
            .pipe
            .entries
            .get_mut(&id)
            .and_then(|e| e.pipe.as_mut())
            .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
            .and_then(|pipe| {
                if start {
                    pipe.read_start()
                } else {
                    pipe.read_stop();
                    Ok(())
                }
            })
    };
    if result.is_ok() {
        let v = c.boolean(start);
        install_members(
            c,
            receiver,
            &[Member::Data(Key::Name("reading"), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[v],
        )?;
    }
    Ok(c.number(
        result
            .err()
            .map_or(0, |e| -e.raw_os_error().unwrap_or(libc::EIO)) as f64,
    ))
}

pub(crate) fn read_start(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    change_read(c, r, true)
}
pub(crate) fn read_stop(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    change_read(c, r, false)
}

fn reference(c: &mut Context<'_>, r: RootId, value: bool) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    if let Some(e) = node_state(c).borrow_mut().native.pipe.entries.get_mut(&id) {
        e.referenced = RefState::from(value);
        if let Some(p) = &mut e.pipe {
            p.reference(value);
        }
    }
    Ok(c.undefined())
}

pub(crate) fn ref_handle(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    reference(c, r, true)
}
pub(crate) fn unref_handle(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    reference(c, r, false)
}

pub(crate) fn has_ref(c: &mut Context<'_>, r: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let yes = node_state(c)
        .borrow()
        .native
        .pipe
        .entries
        .get(&id)
        .is_some_and(|e| e.referenced.has_ref());
    Ok(c.boolean(yes))
}

pub(crate) fn fd(c: &mut Context<'_>, r: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let fd = node_state(c)
        .borrow()
        .native
        .pipe
        .entries
        .get(&id)
        .and_then(|e| {
            e.pipe
                .as_ref()
                .and_then(Pipe::descriptor)
                .map(|fd| fd.as_raw_fd())
                .or_else(|| e.bound_listener.as_ref().map(AsRawFd::as_raw_fd))
        })
        .unwrap_or(-1);
    Ok(c.number(fd as f64))
}

pub(crate) fn queue(c: &mut Context<'_>, r: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let n = node_state(c)
        .borrow()
        .native
        .pipe
        .entries
        .get(&id)
        .and_then(|e| e.pipe.as_ref())
        .map_or(0, Pipe::queued_bytes);
    Ok(c.number(n as f64))
}
