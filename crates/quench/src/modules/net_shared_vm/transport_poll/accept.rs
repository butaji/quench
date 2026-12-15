//! Accepted TCP connections: a new socket goes to its listener's `net` server, or to the native
//! listener's `onconnection` resource.
use super::net_queue::{queue_net_method_completion, retained_root, NetDelivery};
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::native_async_wrap::Resource;
use crate::modules::net_shared_vm;
use crate::modules::shared_event_loop::{CallbackExecution, CallbackLifetime, SharedCallback};
use quench_runtime::{RootId, Runtime, Value};
use std::cell::RefCell;
use std::rc::Rc;
use crate::host::shared_vm::operation;

/// Hands an accepted socket to its listener, reporting whether a callback was queued. A socket
/// whose listener has neither a `net` server nor a native handle is closed.
pub(super) fn deliver_accepted(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    listener: u64,
    socket: u64,
) -> Result<bool, String> {
    let Some(server_handle) = listener_handle(runtime, shared_state, listener)? else {
        net_shared_vm::close_socket(&mut shared_state.borrow_mut().tcp, socket);
        return Ok(false);
    };
    let client_handle = accepted_client_handle(runtime, socket, server_handle)?;
    let success = runtime.root(Value::number(0.0));
    if let Some(resource) = crate::modules::native_async_wrap::tcp_resource(shared_state, listener)
    {
        invoke_native_onconnection(
            runtime,
            program,
            shared_state,
            socket,
            resource,
            [server_handle, client_handle],
        )?;
    } else {
        queue_net_method_completion(
            runtime,
            shared_state,
            server_handle,
            "onconnection",
            &[success, client_handle],
            Some(NetDelivery::Connection(socket)),
        )?;
    }
    runtime.release_root(success);
    runtime.release_root(client_handle);
    runtime.release_root(server_handle);
    Ok(true)
}

/// The handle that accepts for a listener: a native listener's handle, else the `_handle` of its
/// public `net` server. None when the listener has neither.
fn listener_handle(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    listener: u64,
) -> Result<Option<RootId>, String> {
    let (net_server, native_handle) = {
        let host = shared_state.borrow();
        (
            host.net.servers.get(&listener).map(|server| server.root),
            host.native.tcp_listeners.get(&listener).copied(),
        )
    };
    if let Some(handle) = native_handle {
        let root = runtime.root(
            runtime
                .rooted_value(handle)
                .ok_or("native TCP listener expired")?,
        );
        return Ok(Some(root));
    }
    let Some(server) = net_server else {
        return Ok(None);
    };
    let key = runtime.string_rooted("_handle");
    let handle = runtime
        .get_property_rooted(server, key)
        .map_err(|error| error.to_string())?;
    runtime.release_root(key);
    Ok(Some(handle))
}

/// Creates the `net` socket handle of an accepted connection (`netSocketCreateHandle`).
fn accepted_client_handle(
    runtime: &mut Runtime<NodeHost>,
    socket: u64,
    server_handle: RootId,
) -> Result<RootId, String> {
    let create = runtime
        .host_function(operation!("netSocketCreateHandle"))
        .map_err(|error| error.to_string())?;
    let undefined = runtime.root(Value::UNDEFINED);
    let id = runtime.root(Value::number(socket as f64));
    let client_handle = runtime.call_rooted(create, undefined, &[id, server_handle]);
    runtime.release_root(create);
    runtime.release_root(undefined);
    runtime.release_root(id);
    client_handle.map_err(|error| error.to_string())
}

/// Invokes a native listener's `onconnection` on its resource with the accepted handle, then
/// releases the socket's delivery.
fn invoke_native_onconnection(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    resource: Resource,
    [server_handle, client_handle]: [RootId; 2],
) -> Result<(), String> {
    let key = runtime.string_rooted("onconnection");
    let receiver = retained_root(runtime, server_handle, "retained native listener");
    let resource_root = retained_root(runtime, server_handle, "retained native listener resource");
    let status = runtime.root(Value::number(0.0));
    let client = retained_root(runtime, client_handle, "accepted native TCP handle");
    let callback = runtime.root(Value::UNDEFINED);
    let invoked = crate::modules::process_shared_vm::invoke_async_callback(
        runtime,
        program,
        SharedCallback {
            execution: Some(CallbackExecution {
                lifetime: CallbackLifetime::Resource,
                optional_callback: Some(key),
                id: resource.id,
                resource: resource_root,
            }),
            callback,
            receiver,
            args: vec![status, client],
        },
    );
    net_shared_vm::release_delivery(&mut shared_state.borrow_mut().tcp, socket);
    invoked
}
