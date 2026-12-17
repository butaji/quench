//! Routes each transport event to the handler of its kind: TLS announcements, connection and
//! write completions, stream data and ends, and the close of a socket or raw handle.
use super::accept::deliver_accepted;
use super::native::{cancel_native_requests, complete_native_request, queue_native_read};
use super::net_queue::{
    buffer_from_bytes, live_net_socket_root, net_socket_error_with_code, queue_connection_event,
    queue_net_event, queue_net_method, queue_net_method_completion, queue_tls_announcement,
    queue_write_callback, set_number, set_text, tcp_connect_error, NetDelivery,
};
use super::transport_error::deliver_error;
use crate::host::shared_vm::operation;
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::net_connect_error::TcpConnectFailure;
use crate::modules::net_shared_vm::{self, TransportEvent};
use crate::modules::shared_event_loop::{CallbackExecution, SharedCallback};
use quench_runtime::{RootId, Runtime, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// Delivers one transport event, reporting whether it queued a callback.
pub(super) fn deliver_event(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    event: TransportEvent,
) -> Result<bool, String> {
    match event {
        TransportEvent::Accepted { listener, socket } => {
            deliver_accepted(runtime, program, shared_state, listener, socket)
        }
        TransportEvent::NativeConnectComplete { request, status } => {
            complete_native_request(runtime, program, shared_state, request, status)
        }
        TransportEvent::NativeShutdownComplete { request }
        | TransportEvent::NativeWriteComplete { request } => {
            complete_native_request(runtime, program, shared_state, request, 0)
        }
        TransportEvent::WriteComplete { socket } => {
            deliver_write_complete(runtime, shared_state, socket)
        }
        TransportEvent::Connected { socket } => deliver_connected(runtime, shared_state, socket),
        TransportEvent::ConnectError { socket, failure } => {
            deliver_connect_error(runtime, shared_state, socket, &failure)
        }
        #[cfg(unix)]
        TransportEvent::LocalConnectError {
            socket,
            error,
            path,
        } => deliver_local_connect_error(runtime, shared_state, socket, &error, &path),
        _ => deliver_stream_event(runtime, program, shared_state, event),
    }
}

/// Delivers a socket's TLS, stream and close events: the TLS announcements, data, end, errors
/// and the close of a socket or datagram handle.
fn deliver_stream_event(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    event: TransportEvent,
) -> Result<bool, String> {
    match event {
        TransportEvent::Secure { socket } => deliver_secure(runtime, shared_state, socket),
        TransportEvent::Session { socket, session } => {
            queue_tls_announcement(runtime, shared_state, socket, "session", &session)
        }
        TransportEvent::Keylog { socket, line } => {
            queue_tls_announcement(runtime, shared_state, socket, "keylog", &line)
        }
        TransportEvent::Data { socket, bytes } => {
            deliver_data(runtime, shared_state, socket, bytes)
        }
        TransportEvent::End { socket } => deliver_end(runtime, shared_state, socket),
        TransportEvent::DatagramCloseCompleted { id } => {
            crate::modules::udp_binding::queue_close(runtime, shared_state, id)
        }
        TransportEvent::CloseCompleted { socket } => {
            deliver_close_completed(runtime, program, shared_state, socket)
        }
        TransportEvent::Error {
            socket,
            error,
            syscall,
        } => deliver_error(runtime, program, shared_state, socket, error, syscall),
        _ => unreachable!("deliver_event routes the connection and write events itself"),
    }
}

/// The TLS handshake finished: the socket emits `secure`.
fn deliver_secure(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
) -> Result<bool, String> {
    let Some(root) = live_net_socket_root(shared_state, socket) else {
        return Ok(false);
    };
    queue_net_event(runtime, shared_state, root, "secure", &[])?;
    Ok(true)
}

/// A write finished: its oldest callback runs.
fn deliver_write_complete(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
) -> Result<bool, String> {
    let callback = shared_state
        .borrow_mut()
        .net
        .sockets
        .get_mut(socket)
        .and_then(|socket| socket.write_callbacks.pop_front());
    let Some(callback) = callback else {
        return Ok(false);
    };
    queue_write_callback(runtime, shared_state, callback, None);
    Ok(true)
}

/// The outgoing connection is established: the socket emits `connect`.
fn deliver_connected(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
) -> Result<bool, String> {
    let Some(root) = live_net_socket_root(shared_state, socket) else {
        return Ok(false);
    };
    queue_connection_event(runtime, shared_state, root, "connect", &[], socket)?;
    Ok(true)
}

/// A TCP connect failed: the socket is destroyed with the failure as its error.
fn deliver_connect_error(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    failure: &TcpConnectFailure,
) -> Result<bool, String> {
    if let Some(net_root) = live_net_socket_root(shared_state, socket) {
        let error = tcp_connect_error(runtime, failure)?;
        queue_net_method(runtime, shared_state, net_root, "destroy", &[error])?;
        runtime.release_root(error);
    }
    Ok(true)
}

/// A local-socket connect failed: the socket is destroyed with a `connect` error carrying the
/// errno, syscall and path.
#[cfg(unix)]
fn deliver_local_connect_error(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    error: &std::io::Error,
    path: &str,
) -> Result<bool, String> {
    if let Some(root) = live_net_socket_root(shared_state, socket) {
        let errno = error.raw_os_error().map(|errno| -f64::from(errno));
        let code = errno
            .map(crate::modules::util_system_error_shared_vm::system_error_name)
            .unwrap_or_else(|| "UNKNOWN".to_owned());
        let error = net_socket_error_with_code(runtime, &format!("connect {code} {path}"), &code)?;
        if let Some(errno) = errno {
            set_number(runtime, error, "errno", errno)?;
        }
        set_text(runtime, error, "syscall", "connect")?;
        set_text(runtime, error, "address", path)?;
        queue_net_method(runtime, shared_state, root, "destroy", &[error])?;
        runtime.release_root(error);
    }
    Ok(true)
}

/// Bytes arrived: a native read takes them when the socket is raw, else the `net` socket's
/// `push` receives a Buffer copy.
fn deliver_data(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    bytes: Vec<u8>,
) -> Result<bool, String> {
    let length = bytes.len();
    if queue_native_read(
        runtime,
        shared_state,
        socket,
        Some(bytes.as_slice()),
        length as i32,
    )? {
        return Ok(true);
    }
    if let Some(root) = live_net_socket_root(shared_state, socket) {
        let chunk = buffer_from_bytes(runtime, bytes)?;
        queue_net_method_completion(
            runtime,
            shared_state,
            root,
            "push",
            &[chunk],
            Some(NetDelivery::Data(socket, length)),
        )?;
        runtime.release_root(chunk);
        return Ok(true);
    }
    net_shared_vm::release_delivery(&mut shared_state.borrow_mut().tcp, socket);
    Ok(false)
}

/// The peer ended its half: a native read reports EOF, else the `net` socket's `push` gets null.
fn deliver_end(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
) -> Result<bool, String> {
    if queue_native_read(
        runtime,
        shared_state,
        socket,
        None,
        crate::modules::stream_binding::UV_EOF,
    )? {
        return Ok(true);
    }
    let Some(root) = live_net_socket_root(shared_state, socket) else {
        return Ok(false);
    };
    let eof = runtime.root(Value::NULL);
    queue_net_method_completion(
        runtime,
        shared_state,
        root,
        "push",
        &[eof],
        Some(NetDelivery::Eof),
    )?;
    runtime.release_root(eof);
    Ok(true)
}

/// A close finished: the raw handle's close callback and the `net` socket's close both run,
/// when each exists.
fn deliver_close_completed(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
) -> Result<bool, String> {
    cancel_native_requests(runtime, program, shared_state, socket, -libc::ECANCELED)?;
    let reader = shared_state
        .borrow_mut()
        .native
        .stream
        .readers
        .remove(&socket);
    if let Some(reader) = reader {
        runtime.release_root(reader);
    }
    let (root, callback) = {
        let mut state = shared_state.borrow_mut();
        (
            state.net.closing_sockets.remove(socket),
            state.net.socket_close_completed,
        )
    };
    let raw_progressed = queue_native_close_callback(runtime, shared_state, socket)?;
    let socket_progressed = if let Some(root) = root {
        queue_socket_close(runtime, shared_state, root, callback)?;
        true
    } else {
        false
    };
    Ok(raw_progressed || socket_progressed)
}

/// Schedules `netHandleCloseComplete` for a raw handle that asked for close, reporting whether
/// one was queued.
fn queue_native_close_callback(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
) -> Result<bool, String> {
    let raw_callback = shared_state
        .borrow_mut()
        .net
        .handle_close_callbacks
        .remove(socket);
    let Some(handle) = raw_callback else {
        return Ok(false);
    };
    let callback = runtime
        .host_function(operation!("netHandleCloseComplete"))
        .map_err(|error| error.to_string())?;
    let execution = native_close_execution(runtime, shared_state, socket, handle)?;
    shared_state
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(SharedCallback {
            execution,
            callback,
            receiver: handle,
            args: Vec::new(),
        });
    Ok(true)
}

/// The resource a raw handle's close callback runs on, when the socket has a TCP resource.
fn native_close_execution(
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
            .ok_or("native close handle expired")?,
    );
    let symbol = shared_state
        .borrow()
        .net
        .handle_onclose_symbol
        .ok_or("native TCP close symbol missing")?;
    let key = runtime.root(
        runtime
            .rooted_value(symbol)
            .ok_or("native TCP close symbol expired")?,
    );
    Ok(Some(CallbackExecution::operation(
        Some(key),
        resource.id,
        owner,
    )))
}

/// Schedules the socket's close callback, which receives the socket root it transfers.
fn queue_socket_close(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    root: RootId,
    callback: Option<RootId>,
) -> Result<(), String> {
    let callback = callback.ok_or("native socket close callback unavailable")?;
    let callback = runtime.root(
        runtime
            .rooted_value(callback)
            .ok_or("socket close callback expired")?,
    );
    let receiver = runtime.root(Value::UNDEFINED);
    // Transfer the retained socket root into the scheduled callback.
    shared_state
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(SharedCallback {
            execution: None,
            callback,
            receiver,
            args: vec![root, runtime.root(Value::TRUE)],
        });
    Ok(())
}
