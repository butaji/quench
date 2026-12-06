//! Native stream reads and requests: the deliveries and completions that the transport pump
//! hands to the raw stream handles, and the cancellation of a socket's pending requests.
use super::net_queue::retained_root;
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::buffer_codec::latin1_text;
use crate::modules::net_shared_vm;
use crate::modules::shared_event_loop::{CallbackExecution, CallbackLifetime, SharedCallback};
use crate::modules::stream_binding::{PendingRequest, RequestKind};
use quench_runtime::{RootId, RootedError, Runtime, Value};
use std::cell::RefCell;
use std::rc::Rc;

pub(super) fn queue_native_read(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    bytes: Option<&[u8]>,
    count: i32,
) -> Result<bool, String> {
    let Some(handle) = native_reader(shared_state, socket) else {
        return Ok(false);
    };
    let payload = read_payload(runtime, bytes)?;
    let callback = runtime
        .host_function(crate::host::shared_vm::operation!(
            "nativeStreamDeliverRead"
        ))
        .map_err(|e| e.to_string())?;
    let receiver = runtime.root(
        runtime
            .rooted_value(handle)
            .ok_or("raw native handle expired")?,
    );
    let execution = read_execution(runtime, shared_state, socket, handle)?;
    let count = runtime.root(Value::number(f64::from(count)));
    let id = runtime.root(Value::number(socket as f64));
    shared_state
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(SharedCallback {
            execution,
            callback,
            receiver,
            args: vec![payload, count, id],
        });
    Ok(true)
}

/// The raw reader of a socket. Public Socket ownership is authoritative after admission and
/// adoption, so a live `net` socket has no native reader here.
fn native_reader(shared_state: &Rc<RefCell<SharedNodeState>>, socket: u64) -> Option<RootId> {
    let state = shared_state.borrow();
    if state.net.sockets.contains_key(&socket) {
        return None;
    }
    state.native.stream.readers.get(&socket).copied()
}

/// The payload of a read: the bytes copied into a string, or undefined for an EOF or error.
fn read_payload(runtime: &mut Runtime<NodeHost>, bytes: Option<&[u8]>) -> Result<RootId, String> {
    let Some(bytes) = bytes else {
        return Ok(runtime.root(Value::UNDEFINED));
    };
    let operation = runtime
        .host_function(crate::host::shared_vm::operation!("nativeStreamCopyRead"))
        .map_err(|e| e.to_string())?;
    let undefined = runtime.root(Value::UNDEFINED);
    let text = runtime.string_rooted(&latin1_text(bytes));
    let result = runtime.call_rooted(operation, undefined, &[text]);
    runtime.release_root(operation);
    runtime.release_root(undefined);
    runtime.release_root(text);
    result.map_err(|e| e.to_string())
}

/// The native resource a read is delivered on, when the socket has a TCP resource.
fn read_execution(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    handle: RootId,
) -> Result<Option<CallbackExecution>, String> {
    let Some(resource) = crate::modules::native_async_wrap::tcp_resource(shared_state, socket)
    else {
        return Ok(None);
    };
    let owner = runtime.root(
        runtime
            .rooted_value(handle)
            .ok_or("native read handle expired")?,
    );
    Ok(Some(CallbackExecution {
        id: resource.id,
        resource: owner,
        lifetime: CallbackLifetime::Resource,
        optional_callback: None,
    }))
}

pub(super) fn complete_native_request(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    request: RootId,
    status: i32,
) -> Result<bool, String> {
    let Some(pending) = take_native_request(shared_state, request) else {
        return Ok(false);
    };
    let admitted = pending
        .lease
        .resource()
        .expect("queued native request has an admitted AsyncWrap resource");
    let resource = retained_root(runtime, request, "retained native request root");
    let status_root = runtime.root(Value::number(f64::from(status)));
    let connect = pending.kind == RequestKind::Connect;
    let prepared = prepare_native_completion(runtime, request, status_root, connect);
    let undefined = runtime.root(Value::UNDEFINED);
    let mut callback = SharedCallback {
        execution: Some(CallbackExecution {
            lifetime: CallbackLifetime::Operation,
            optional_callback: None,
            id: admitted.id,
            resource,
        }),
        callback: undefined,
        receiver: request,
        args: vec![status_root, pending.handle],
    };
    push_completion_args(runtime, &mut callback, request, status, connect);
    let result = settle_native_completion(runtime, program, callback, prepared);
    if connect {
        net_shared_vm::release_delivery(&mut shared_state.borrow_mut().tcp, pending.socket);
    }
    result.map(|()| true)
}

/// Removes a request from the live table, if it is still there.
fn take_native_request(
    shared_state: &Rc<RefCell<SharedNodeState>>,
    request: RootId,
) -> Option<PendingRequest> {
    let mut state = shared_state.borrow_mut();
    let index = state
        .native
        .stream
        .requests
        .iter()
        .position(|(id, _)| *id == request);
    index
        .and_then(|index| state.native.stream.requests.remove(index))
        .map(|(_, pending)| pending)
}

/// Asks the stream to prepare the completion; a connect publishes no status.
fn prepare_native_completion(
    runtime: &mut Runtime<NodeHost>,
    request: RootId,
    status_root: RootId,
    connect: bool,
) -> Result<RootId, RootedError> {
    let publish_status = runtime.root(if !connect { Value::TRUE } else { Value::FALSE });
    let prepare = runtime
        .host_function(crate::host::shared_vm::operation!(
            "nativeStreamPrepareCompletion",
        ))
        .expect("registered native stream completion preparation");
    let prepared = runtime.call_rooted(prepare, request, &[status_root, publish_status]);
    runtime.release_root(prepare);
    runtime.release_root(publish_status);
    prepared
}

/// Appends the arguments a completion callback receives after its status: a connect passes
/// the request and its outcome, any other completion passes undefined.
fn push_completion_args(
    runtime: &mut Runtime<NodeHost>,
    callback: &mut SharedCallback,
    request: RootId,
    status: i32,
    connect: bool,
) {
    if !connect {
        callback.args.push(runtime.root(Value::UNDEFINED));
        return;
    }
    callback
        .args
        .push(retained_root(runtime, request, "retained connect request"));
    callback.args.push(runtime.root(if status == 0 {
        Value::TRUE
    } else {
        Value::FALSE
    }));
    callback.args.push(runtime.root(if status == 0 {
        Value::TRUE
    } else {
        Value::FALSE
    }));
}

/// Runs a prepared completion: a settled callback is invoked, a replaced one is released, and a
/// failed preparation is routed as a callback failure.
fn settle_native_completion(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    mut callback: SharedCallback,
    prepared: Result<RootId, RootedError>,
) -> Result<(), String> {
    match prepared {
        Ok(value)
            if runtime
                .rooted_value(value)
                .is_some_and(|v| v.is_undefined()) =>
        {
            runtime.release_root(value);
            crate::modules::process_shared_vm::release_callback(runtime, callback);
            Ok(())
        }
        Ok(value) => {
            runtime.release_root(callback.callback);
            callback.callback = value;
            crate::modules::process_shared_vm::invoke_async_callback(runtime, program, callback)
        }
        Err(error) => {
            let result =
                crate::modules::process_shared_vm::route_callback_failure(runtime, program, error);
            crate::modules::process_shared_vm::release_callback(runtime, callback);
            result
        }
    }
}

pub(super) fn cancel_native_requests(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    status: i32,
) -> Result<(), String> {
    let requests = shared_state
        .borrow()
        .native
        .stream
        .requests
        .iter()
        .filter_map(|(request, p)| (p.socket == socket).then_some(*request))
        .collect::<Vec<_>>();
    for request in requests {
        complete_native_request(runtime, program, shared_state, request, status)?;
    }
    Ok(())
}
