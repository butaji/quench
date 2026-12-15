//! Queues the `net` events, completions and buffers that the transport pump hands to JavaScript.
use crate::host::node_host::NetServerPhase;
use crate::host::shared_vm::marked_operation;
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::node_errors_shared_vm::codes::Code;
use quench_runtime::{RootId, Runtime, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// Slots a completion retains ahead of the event's arguments: its callback and one delivery id.
const COMPLETION_RETAINED_PREFIX: usize = 2;

pub(super) fn queue_write_callback(
    runtime: &mut Runtime<NodeHost>,
    state: &Rc<RefCell<SharedNodeState>>,
    callback: RootId,
    error: Option<RootId>,
) {
    let receiver = runtime.root(Value::UNDEFINED);
    let args = error
        .into_iter()
        .map(|error| runtime.root(runtime.rooted_value(error).expect("live write error")))
        .collect();
    state.borrow_mut().scheduler.queue_shared_next_tick(
        crate::modules::shared_event_loop::SharedCallback {
            execution: None,
            callback,
            receiver,
            args,
        },
    );
}

pub(super) fn net_error(runtime: &mut Runtime<NodeHost>, message: &str) -> Result<RootId, String> {
    runtime
        .error_rooted(message)
        .map_err(|error| error.to_string())
}

pub(super) fn tcp_connect_error(
    runtime: &mut Runtime<NodeHost>,
    failure: &crate::modules::net_connect_error::TcpConnectFailure,
) -> Result<RootId, String> {
    let error = net_error(runtime, &failure.message())?;
    if let Some(errno) = failure.errno() {
        set_number(runtime, error, "errno", errno)?;
    }
    set_text(runtime, error, "code", &failure.code())?;
    set_text(runtime, error, "syscall", failure.syscall())?;
    if let Some(address) = failure.address() {
        set_text(runtime, error, "address", &address.ip().to_string())?;
        set_number(runtime, error, "port", f64::from(address.port()))?;
    }
    Ok(error)
}

pub(super) fn net_socket_error_with_code(
    runtime: &mut Runtime<NodeHost>,
    message: &str,
    code: &str,
) -> Result<RootId, String> {
    let error = net_error(runtime, message)?;
    set_text(runtime, error, "code", code)?;
    Ok(error)
}

pub(super) fn tls_socket_path(
    runtime: &mut Runtime<NodeHost>,
    socket: RootId,
) -> Result<Option<String>, String> {
    let mut roots = Vec::new();
    let result = (|| {
        let options_key = runtime.string_rooted("_tlsOptions");
        roots.push(options_key);
        let options = runtime
            .get_property_rooted(socket, options_key)
            .map_err(|error| error.to_string())?;
        roots.push(options);
        if runtime
            .rooted_value(options)
            .is_none_or(|value| value.is_undefined() || value.is_null())
        {
            return Ok(None);
        }
        let path_key = runtime.string_rooted("path");
        roots.push(path_key);
        let path = runtime
            .get_property_rooted(options, path_key)
            .map_err(|error| error.to_string())?;
        roots.push(path);
        runtime
            .string_text_rooted(path)
            .map_err(|error| error.to_string())
    })();
    for root in roots.into_iter().rev() {
        runtime.release_root(root);
    }
    result
}

pub(super) fn emit_net_server_events(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
) -> Result<bool, String> {
    let (listening, closed) = {
        let mut host = shared_state.borrow_mut();
        let servers = &mut host.net.servers;
        let listening = servers
            .iter_mut()
            .filter_map(|(id, server)| {
                (server.phase == NetServerPhase::PendingListen).then(|| {
                    server.phase = NetServerPhase::Listening;
                    (*id, server.root)
                })
            })
            .collect::<Vec<_>>();
        let ids = servers
            .iter()
            .filter_map(|(id, server)| {
                (server.phase == NetServerPhase::Closing && server.connections.is_empty())
                    .then_some(*id)
            })
            .collect::<Vec<_>>();
        let closed = ids
            .into_iter()
            .filter_map(|id| servers.remove(&id).map(|server| server.root))
            .collect::<Vec<_>>();
        (listening, closed)
    };
    for (_, root) in &listening {
        queue_net_event(runtime, shared_state, *root, "listening", &[])?;
    }
    for root in &closed {
        queue_net_event(runtime, shared_state, *root, "close", &[])?;
        runtime.release_root(*root);
    }
    Ok(!listening.is_empty() || !closed.is_empty())
}

/// Queue `socket.emit(name, Buffer)` for bytes its TLS session reported; whether the socket
/// was still live to hear it.
pub(super) fn queue_tls_announcement(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    name: &str,
    bytes: &[u8],
) -> Result<bool, String> {
    let root = shared_state
        .borrow()
        .net
        .sockets
        .get(&socket)
        .map(|socket| socket.root);
    let Some(root) = root else {
        return Ok(false);
    };
    let chunk = buffer_from_bytes(runtime, bytes)?;
    let queued = queue_net_event(runtime, shared_state, root, name, &[chunk]);
    runtime.release_root(chunk);
    queued.map(|()| true)
}

pub(super) fn queue_net_event(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    receiver: RootId,
    name: &str,
    args: &[RootId],
) -> Result<(), String> {
    let event = runtime.string_rooted(name);
    let mut event_args = Vec::with_capacity(args.len() + 1);
    event_args.push(event);
    event_args.extend_from_slice(args);
    let result = queue_net_method(runtime, shared_state, receiver, "emit", &event_args);
    runtime.release_root(event);
    result
}

pub(super) fn queue_connection_event(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    receiver: RootId,
    name: &str,
    args: &[RootId],
    socket: u64,
) -> Result<(), String> {
    let event = runtime.string_rooted(name);
    let mut event_args = Vec::with_capacity(args.len() + 1);
    event_args.push(event);
    event_args.extend_from_slice(args);
    let result = queue_net_method_completion(
        runtime,
        shared_state,
        receiver,
        "emit",
        &event_args,
        Some(NetDelivery::Connect(socket)),
    );
    runtime.release_root(event);
    result
}

pub(super) fn queue_net_method(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    receiver: RootId,
    method: &str,
    args: &[RootId],
) -> Result<(), String> {
    queue_net_method_completion(runtime, shared_state, receiver, method, args, None)
}
pub(super) enum NetDelivery {
    Connection(u64),
    Connect(u64),
    Data(u64, usize),
    Eof,
}
pub(super) fn queue_net_method_completion(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    receiver: RootId,
    method: &str,
    args: &[RootId],
    completion: Option<NetDelivery>,
) -> Result<(), String> {
    let (callback, receiver) = method_and_receiver(runtime, receiver, method)?;
    let mut retained_args = Vec::with_capacity(
        args.len()
            + if completion.is_some() {
                COMPLETION_RETAINED_PREFIX
            } else {
                0
            },
    );
    let callback = match completion {
        Some(completion) => completion_callback(runtime, callback, completion, &mut retained_args)?,
        None => callback,
    };
    retain_event_args(runtime, args, &mut retained_args)?;
    shared_state.borrow_mut().scheduler.queue_shared_next_tick(
        crate::modules::shared_event_loop::SharedCallback {
            execution: None,
            callback,
            receiver,
            args: retained_args,
        },
    );
    Ok(())
}

/// The method a net socket runs, and a root for the receiver it runs on.
fn method_and_receiver(
    runtime: &mut Runtime<NodeHost>,
    receiver: RootId,
    method: &str,
) -> Result<(RootId, RootId), String> {
    let key = runtime.string_rooted(method);
    let callback = runtime
        .get_property_rooted(receiver, key)
        .map_err(|error| error.to_string())?;
    runtime.release_root(key);
    let receiver = runtime.root(
        runtime
            .rooted_value(receiver)
            .ok_or("net socket is unavailable")?,
    );
    Ok((callback, receiver))
}

/// Retains each event argument as a root of its own.
fn retain_event_args(
    runtime: &mut Runtime<NodeHost>,
    args: &[RootId],
    retained_args: &mut Vec<RootId>,
) -> Result<(), String> {
    for arg in args {
        retained_args.push(
            runtime.root(
                runtime
                    .rooted_value(*arg)
                    .ok_or("net event argument is unavailable")?,
            ),
        );
    }
    Ok(())
}

/// The host operation that delivers a completion, retaining the original callback and the
/// delivery's own ids ahead of the event arguments.
fn completion_callback(
    runtime: &mut Runtime<NodeHost>,
    callback: RootId,
    completion: NetDelivery,
    retained_args: &mut Vec<RootId>,
) -> Result<RootId, String> {
    retained_args.push(callback);
    let operation = match completion {
        NetDelivery::Connection(socket) => {
            retained_args.push(runtime.root(Value::number(socket as f64)));
            marked_operation!("netDeliverConnection")
        }
        NetDelivery::Connect(socket) => {
            retained_args.push(runtime.root(Value::number(socket as f64)));
            marked_operation!("netDeliverConnect")
        }
        NetDelivery::Data(socket, length) => {
            retained_args.push(runtime.root(Value::number(socket as f64)));
            retained_args.push(runtime.root(Value::number(length as f64)));
            marked_operation!("netDeliverData")
        }
        NetDelivery::Eof => marked_operation!("netDeliverEof"),
    };
    runtime
        .host_function(operation.id())
        .map_err(|error| error.to_string())
}

/// A Buffer holding a copy of `bytes`: a Uint8Array owning the one copy, and
/// `Buffer.from(arrayBuffer)` over its store, which Buffer shares rather than copies.
pub(super) fn buffer_from_bytes(
    runtime: &mut Runtime<NodeHost>,
    bytes: impl Into<Vec<u8>>,
) -> Result<RootId, String> {
    let view = runtime
        .uint8_array_from_rooted(bytes.into())
        .map_err(|error| error.to_string())?;
    let store_key = runtime.string_rooted("buffer");
    let store = runtime.get_property_rooted(view, store_key);
    runtime.release_root(store_key);
    runtime.release_root(view);
    let store = store.map_err(|error| error.to_string())?;
    let global = runtime.global_root().map_err(|error| error.to_string())?;
    let buffer_key = runtime.string_rooted("Buffer");
    let buffer = runtime.get_property_rooted(global, buffer_key);
    runtime.release_root(buffer_key);
    runtime.release_root(global);
    let buffer = buffer.map_err(|error| error.to_string())?;
    let from_key = runtime.string_rooted("from");
    let from = runtime.get_property_rooted(buffer, from_key);
    runtime.release_root(from_key);
    let chunk = from.and_then(|from| {
        let chunk = runtime.call_rooted(from, buffer, &[store]);
        runtime.release_root(from);
        chunk
    });
    runtime.release_root(buffer);
    runtime.release_root(store);
    chunk.map_err(|error| error.to_string())
}
pub(super) fn set_text(
    runtime: &mut Runtime<NodeHost>,
    object: RootId,
    name: &str,
    value: &str,
) -> Result<(), String> {
    let value = runtime.string_rooted(value);
    set_named(runtime, object, name, value)
}

pub(super) fn set_number(
    runtime: &mut Runtime<NodeHost>,
    object: RootId,
    name: &str,
    value: f64,
) -> Result<(), String> {
    let value = runtime.root(Value::number(value));
    set_named(runtime, object, name, value)
}

pub(super) fn set_bool(
    runtime: &mut Runtime<NodeHost>,
    object: RootId,
    name: &str,
    value: bool,
) -> Result<(), String> {
    let value = runtime.root(if value { Value::TRUE } else { Value::FALSE });
    set_named(runtime, object, name, value)
}

pub(super) fn set_named(
    runtime: &mut Runtime<NodeHost>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), String> {
    let result = runtime.set_named_property_rooted(object, name, value);
    runtime.release_root(value);
    accepted(result.map_err(|error| format!("HTTP property {name}: {error}"))?)
}

/// A required property write's outcome: a refusal is an error.
pub(super) fn accepted(written: bool) -> Result<(), String> {
    if written {
        Ok(())
    } else {
        Err("shared HTTP object rejected a required property".into())
    }
}

/// The public `net` socket's root, while the socket is still live.
pub(super) fn live_net_socket_root(
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
) -> Option<RootId> {
    shared_state
        .borrow()
        .net
        .sockets
        .get(&socket)
        .map(|socket| socket.root)
}

/// A new root for `value`, which must still be live.
pub(super) fn retained_root(
    runtime: &mut Runtime<NodeHost>,
    value: RootId,
    expired: &str,
) -> RootId {
    runtime.root(runtime.rooted_value(value).expect(expired))
}
