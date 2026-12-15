//! Pipe reads: delivering received chunks and end-of-stream to the handle's `onread`, adopting
//! the handles a read carried (`prepare_read`), and completing a read (`read_complete`).
use super::id;
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::ipc_pipe::Chunk;
use crate::modules::js::{node_state, Context};
use crate::modules::native_async_wrap::Resource;
use crate::modules::shared_event_loop::{CallbackExecution, CallbackLifetime, SharedCallback};
use quench_runtime::{ResidualProgram, RootId, RootedError, Runtime, Value};
use std::{cell::RefCell, os::fd::OwnedFd, rc::Rc};

/// Stores a received chunk under a fresh token and delivers the read to the handle.
pub(super) fn deliver_chunk(
    runtime: &mut Runtime<NodeHost>,
    program: &ResidualProgram,
    shared: &Rc<RefCell<SharedNodeState>>,
    handle: RootId,
    chunk: Chunk,
) -> Result<(), String> {
    let token = {
        let mut state = shared.borrow_mut();
        let token = state.native.pipe.next_read;
        state.native.pipe.next_read += 1;
        state.native.pipe.reads.insert(token, chunk);
        token
    };
    let token = runtime.root(Value::number(token as f64));
    deliver_read_runtime(runtime, program, handle, token)?;
    runtime.release_root(token);
    Ok(())
}

/// Delivers end-of-stream, a `null` read, to the handle.
pub(super) fn deliver_end(
    runtime: &mut Runtime<NodeHost>,
    program: &ResidualProgram,
    handle: RootId,
) -> Result<(), String> {
    let null = runtime.root(Value::NULL);
    deliver_read_runtime(runtime, program, handle, null)?;
    runtime.release_root(null);
    Ok(())
}

/// Native read callbacks enter their real HandleWrap context. Each kernel read
/// returns control before a subsequent recvmsg so guest readStop/close is authoritative.
fn deliver_read_runtime(
    runtime: &mut Runtime<NodeHost>,
    program: &ResidualProgram,
    handle: RootId,
    token: RootId,
) -> Result<(), String> {
    let shared = runtime.host_mut().shared_state();
    let Some(resource) = live_resource(&shared, handle) else {
        return Ok(());
    };
    let prepare = runtime
        .host_function(crate::host::shared_vm::operation!("nativePipePrepareRead"))
        .map_err(|e| runtime.format_error(program, &e.error))?;
    let prepared = runtime.call_rooted(prepare, handle, &[token]);
    runtime.release_root(prepare);
    match prepared {
        Ok(value) => {
            runtime.release_root(value);
        }
        Err(error) => {
            return crate::modules::process_shared_vm::route_callback_failure(
                runtime, program, error,
            );
        }
    }
    if live_resource(&shared, handle).is_none() {
        forget_read(runtime, &shared, token);
        return Ok(());
    }
    let invocation = read_invocation(runtime, program, handle, token, resource)?;
    crate::modules::process_shared_vm::invoke_async_callback(runtime, program, invocation)
}

/// The resource of the handle's open endpoint, when it has one.
fn live_resource(shared: &Rc<RefCell<SharedNodeState>>, handle: RootId) -> Option<Resource> {
    shared
        .borrow()
        .native
        .pipe
        .entries
        .values()
        .find(|e| e.owner == handle && e.liveness.is_open())
        .map(|e| e.resource)
}

/// Forgets the chunk a read token names, once the handle has no open endpoint to read for.
fn forget_read(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
    token: RootId,
) {
    if let Some(token) = runtime.rooted_value(token).and_then(Value::as_number) {
        shared
            .borrow_mut()
            .native
            .pipe
            .reads
            .remove(&(token as u64));
    }
}

/// The `nativePipeReadComplete` invocation for a delivered read, owned by the resource.
fn read_invocation(
    runtime: &mut Runtime<NodeHost>,
    program: &ResidualProgram,
    handle: RootId,
    token: RootId,
    resource: Resource,
) -> Result<SharedCallback, String> {
    let callback = runtime
        .host_function(crate::host::shared_vm::operation!("nativePipeReadComplete"))
        .map_err(|e| runtime.format_error(program, &e.error))?;
    let owner_value = runtime
        .rooted_value(handle)
        .ok_or("Pipe read owner missing")?;
    let token_value = runtime
        .rooted_value(token)
        .ok_or("Pipe read token missing")?;
    Ok(SharedCallback {
        execution: Some(CallbackExecution {
            lifetime: CallbackLifetime::Resource,
            optional_callback: None,
            id: resource.id,
            resource: runtime.root(owner_value),
        }),
        callback,
        receiver: runtime.root(owner_value),
        args: vec![runtime.root(token_value)],
    })
}

/// Accept received native handles before MakeCallback, preserving outer execution
/// and ALS while setting only the parent Pipe trigger for UDP initialization.
pub(crate) fn prepare_read(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, handle)?;
    let shared = node_state(c);
    let token = args.first().copied().unwrap_or_else(|| c.undefined());
    if let Some(descriptor) = take_received(c, &shared, token) {
        if !is_open(&shared, id) {
            return Ok(c.undefined());
        }
        let _trigger =
            crate::modules::async_hooks_shared_vm::enter_default_trigger(&shared, id as f64);
        let native = adopt_received(c, descriptor)?;
        install_members(
            c,
            handle,
            &[Member::Data(
                Key::Name("pendingHandle"),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[native],
        )?;
    }
    Ok(c.undefined())
}

/// The descriptor a read token's chunk carries, taken from the table.
fn take_received(
    c: &mut Context<'_>,
    shared: &Rc<RefCell<SharedNodeState>>,
    token: RootId,
) -> Option<OwnedFd> {
    let token = c.rooted_value(token).and_then(Value::as_number)?;
    shared
        .borrow_mut()
        .native
        .pipe
        .reads
        .get_mut(&(token as u64))
        .and_then(|chunk| chunk.descriptor.take())
}

/// Whether the endpoint `id` is present and not closing.
fn is_open(shared: &Rc<RefCell<SharedNodeState>>, id: u64) -> bool {
    shared
        .borrow()
        .native
        .pipe
        .entries
        .get(&id)
        .is_some_and(|e| e.liveness.is_open())
}

/// Adopts a received socket as a UDP or TCP handle, by its socket type.
fn adopt_received(c: &mut Context<'_>, descriptor: OwnedFd) -> Result<RootId, RootedError> {
    let kind = crate::modules::unix_rights::socket_type(&descriptor)
        .map_err(|error| RootedError::host(error.to_string()))?;
    match kind {
        libc::SOCK_DGRAM => crate::modules::udp_binding::from_owned_descriptor(c, descriptor),
        libc::SOCK_STREAM => crate::modules::tcp_binding::from_owned_descriptor(c, descriptor),
        _ => Err(RootedError::host("Unsupported received socket type")),
    }
}

/// The chunk a read token names, removed from the table.
fn take_read(
    c: &mut Context<'_>,
    shared: &Rc<RefCell<SharedNodeState>>,
    token: RootId,
) -> Option<Chunk> {
    let token = c.rooted_value(token).and_then(Value::as_number)?;
    shared
        .borrow_mut()
        .native
        .pipe
        .reads
        .remove(&(token as u64))
}

pub(crate) fn read_complete(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let token = args[0];
    let id = id(c, handle)?;
    let shared = node_state(c);
    let read = take_read(c, &shared, token);
    if !is_open(&shared, id) {
        return Ok(c.undefined());
    }
    if let Some(read) = read {
        if read.descriptor.is_some() {
            return Err(RootedError::host(
                "native Pipe read handle was not prepared",
            ));
        }
        let count = read.bytes.len() as i32;
        let buffer = crate::modules::stream_binding::intrinsic_array_buffer(c, &read.bytes)?;
        crate::modules::stream_binding::call_onread(c, handle, buffer, count, 0)
    } else {
        let no = c.boolean(false);
        install_members(
            c,
            handle,
            &[Member::Data(Key::Name("reading"), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[no],
        )?;
        let null = c.null();
        crate::modules::stream_binding::call_onread(
            c,
            handle,
            null,
            crate::modules::stream_binding::UV_EOF,
            0,
        )
    }
}
