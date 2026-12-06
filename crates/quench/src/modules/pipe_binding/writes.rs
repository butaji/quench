//! Pipe writes: the `writeUtf8String` and `writeBuffer` entries, the immediate attempt, the
//! request queued behind the pipe's writes, and the completions queued for the handle.
use super::{err, error_status, id, WriteRequest};
use crate::host::SharedNodeState;
use crate::modules::js::{get, node_state, Context};
use crate::modules::native_async_wrap::Resource;
use quench_runtime::{RootId, RootedError};
use std::{cell::RefCell, io, os::fd::OwnedFd, rc::Rc};

/// The write's data argument, after the receiver.
const WRITE_DATA_ARG: usize = 1;
/// The write's optional handle argument, after the data.
const WRITE_HANDLE_ARG: usize = 2;

/// `writeUtf8String` (`utf8`) and `writeBuffer`: writes what the pipe takes now, then queues
/// the rest as a request whose completion reports back to the handle.
fn write(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    utf8: bool,
) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let request = args.first().copied().unwrap_or_else(|| c.undefined());
    check_write_request(c, request)?;
    let input = args
        .get(WRITE_DATA_ARG)
        .copied()
        .unwrap_or_else(|| c.undefined());
    let bytes = write_bytes(c, input, utf8)?;
    let size = bytes.len();
    let descriptor = transferred_descriptor(c, args.get(WRITE_HANDLE_ARG).copied())?;
    let shared = node_state(c);
    let rest = if descriptor.is_none() {
        send_now(&shared, id, bytes)
    } else {
        Ok(Some(bytes))
    };
    match rest {
        Ok(None) => publish_write(c, size, 0),
        Ok(Some(bytes)) => queue_request(c, &shared, id, request, bytes, descriptor, size),
        Err(status) => publish_write(c, size, status),
    }
}

/// The request must be a `WriteWrap` for this stream.
fn check_write_request(c: &mut Context<'_>, request: RootId) -> Result<(), RootedError> {
    if crate::modules::stream_binding::request_has_kind(
        c,
        request,
        crate::modules::stream_binding::RequestKind::Write,
    )? {
        return Ok(());
    }
    Err(err(c, "Invalid WriteWrap request")?)
}

/// The bytes of `input`: its UTF-8 for a string, or its `ArrayBufferView` bytes.
fn write_bytes(c: &mut Context<'_>, input: RootId, utf8: bool) -> Result<Vec<u8>, RootedError> {
    if utf8 {
        return Ok(c.to_string(input)?.into_bytes());
    }
    c.view_bytes_rooted(input)
        .ok_or_else(|| RootedError::host("writeBuffer requires ArrayBufferView"))
}

/// The duplicate of the handle argument's descriptor, when a handle travels with the write.
fn transferred_descriptor(
    c: &mut Context<'_>,
    handle: Option<RootId>,
) -> Result<Option<OwnedFd>, RootedError> {
    let Some(handle) = handle.filter(|r| {
        !c.rooted_value(*r)
            .is_some_and(|v| v.is_null() || v.is_undefined())
    }) else {
        return Ok(None);
    };
    let descriptor = if crate::modules::udp_binding::identity(c, handle)?.is_some() {
        crate::modules::udp_binding::duplicate_descriptor(c, handle)?
    } else {
        crate::modules::tcp_binding::duplicate_descriptor(c, handle)?
    };
    Ok(Some(descriptor))
}

/// Writes as much as the pipe takes now: `Ok(None)` when all of `bytes` went out, otherwise
/// `Ok(Some)` with the rest to queue, or `Err` with the status to report.
fn send_now(
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
    mut bytes: Vec<u8>,
) -> Result<Option<Vec<u8>>, i32> {
    match try_write(shared, id, &bytes) {
        Ok(sent) if sent == bytes.len() => Ok(None),
        Ok(sent) => {
            bytes.drain(..sent);
            Ok(Some(bytes))
        }
        Err(error) => Err(error_status(&error)),
    }
}

/// Writes `bytes` to the pipe at once; `EPIPE` when the endpoint has no open pipe.
fn try_write(shared: &Rc<RefCell<SharedNodeState>>, id: u64, bytes: &[u8]) -> io::Result<usize> {
    let state = shared.borrow();
    let pipe = state
        .native
        .pipe
        .entries
        .get(&id)
        .and_then(|e| e.pipe.as_ref());
    match pipe {
        Some(pipe) => pipe.try_write(bytes),
        None => Err(io::Error::from_raw_os_error(libc::EPIPE)),
    }
}

/// Queues `bytes` behind the pipe's writes as a request the event loop completes.
fn queue_request(
    c: &mut Context<'_>,
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
    request: RootId,
    bytes: Vec<u8>,
    descriptor: Option<OwnedFd>,
    size: usize,
) -> Result<RootId, RootedError> {
    let parent = parent_resource(shared, id)?;
    let lease = crate::modules::stream_binding::activate_request(
        c,
        request,
        crate::modules::stream_binding::RequestKind::Write,
        parent,
    )?;
    let token = WriteRequest {
        root: c.retain(request)?,
        lease,
    };
    match enqueue(shared, id, bytes, descriptor, token) {
        Ok(()) => {
            // Admission is asynchronous: original SDK owns request.oncomplete and counted refs.
            crate::modules::stream_binding::publish_write_result(c, size, true, 0)?;
            Ok(c.number(0.0))
        }
        Err((token, error)) => {
            c.release_root(token.root);
            crate::modules::stream_binding::retire_unqueued_request(c, token.lease)?;
            publish_write(c, size, error_status(&error))
        }
    }
}

/// The resource a write's request is attached to: the endpoint's own.
fn parent_resource(
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
) -> Result<Resource, RootedError> {
    shared
        .borrow()
        .native
        .pipe
        .entries
        .get(&id)
        .map(|e| e.resource)
        .ok_or_else(|| RootedError::host("Pipe owner closed"))
}

/// Hands the request to the pipe's queue; on failure the token comes back with the error.
fn enqueue(
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
    bytes: Vec<u8>,
    descriptor: Option<OwnedFd>,
    token: WriteRequest,
) -> Result<(), (WriteRequest, io::Error)> {
    let mut state = shared.borrow_mut();
    let pipe = state
        .native
        .pipe
        .entries
        .get_mut(&id)
        .and_then(|e| e.pipe.as_mut());
    match pipe {
        Some(pipe) => pipe.write(bytes, descriptor, token),
        None => Err((token, io::Error::from_raw_os_error(libc::EPIPE))),
    }
}

/// Publishes a write that finished now with `status` (`0` on success) and returns it.
fn publish_write(c: &mut Context<'_>, size: usize, status: i32) -> Result<RootId, RootedError> {
    crate::modules::stream_binding::publish_write_result(c, size, false, status)?;
    Ok(c.number(f64::from(status)))
}

pub(crate) fn write_utf8(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    write(c, r, a, true)
}

pub(crate) fn write_buffer(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    write(c, r, a, false)
}

/// Queues the completion of a write request for its handle's `oncomplete`.
pub(super) fn queue_write_context(
    c: &mut Context<'_>,
    handle: RootId,
    request: WriteRequest,
    status: i32,
) -> Result<(), RootedError> {
    let status = c.number(status as f64);
    let callback = c.host_function(crate::host::shared_vm::operation!(
        "nativePipeWriteComplete"
    ))?;
    let resource = request
        .lease
        .resource()
        .ok_or_else(|| RootedError::host("queued Pipe request detached"))?;
    let callback = crate::modules::shared_event_loop::SharedCallback {
        execution: Some(crate::modules::shared_event_loop::CallbackExecution {
            lifetime: crate::modules::shared_event_loop::CallbackLifetime::Operation,
            optional_callback: None,
            id: resource.id,
            resource: c.retain(request.root)?,
        }),
        callback: c.retain(callback)?,
        receiver: c.retain(handle)?,
        args: vec![request.root, c.retain(status)?],
    };
    node_state(c)
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(callback);
    Ok(())
}

pub(crate) fn write_complete(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let request = args[0];
    let status = args[1];
    let callback = get(c, request, "oncomplete")?;
    if c.is_callable_rooted(callback)? {
        c.call_rooted(callback, request, &[status, handle, request])?;
    }
    Ok(c.undefined())
}
