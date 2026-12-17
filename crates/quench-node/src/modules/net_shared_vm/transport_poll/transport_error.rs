//! Transport errors: a raw stream's error fails its native requests, and a `net` socket's error
//! is delivered as the argument of its `destroy`, or as a TLS stack's transport error.
use super::native::{cancel_native_requests, queue_native_read};
use super::net_queue::{
    live_net_socket_root, net_socket_error_with_code, queue_net_method, set_number, set_text,
    tls_socket_path,
};
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::handle_state::errno_status;
use crate::modules::shared_event_loop::SharedCallback;
use quench_runtime::{RootId, Runtime, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// Delivers a transport error of `socket`, reporting whether a callback was queued. An error
/// whose socket is neither raw nor a live `net` socket fails the pump.
pub(super) fn deliver_error(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    error: std::io::Error,
    syscall: &'static str,
) -> Result<bool, String> {
    if is_raw_socket(shared_state, socket) {
        deliver_raw_error(runtime, program, shared_state, socket, &error, syscall)?;
    } else {
        deliver_socket_error(runtime, shared_state, socket, &error, syscall)?;
    }
    Ok(true)
}

/// A `net` socket's error is destroyed with the error, or with the TLS stack's transport error.
fn deliver_socket_error(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    error: &std::io::Error,
    syscall: &'static str,
) -> Result<(), String> {
    // The OS error owns errno; presentation never recovers it from
    // localized text. Derive the Node code and syscall message.
    let ssl_error = error
        .get_ref()
        .and_then(|error| error.downcast_ref::<openssl::ssl::Error>());
    let native_io = ssl_error
        .and_then(|error| error.io_error())
        .unwrap_or(error);
    let (errno, code) = os_error_code(native_io);
    let message = format!("{syscall} {code}");
    let Some(net_root) = live_net_socket_root(shared_state, socket) else {
        return Err(format!("shared socket failed: {message}"));
    };
    if let Some(stack) = ssl_error.and_then(|error| error.ssl_error()) {
        return queue_tls_transport_error(runtime, shared_state, socket, net_root, stack);
    }
    let error = net_socket_error_with_code(runtime, &message, &code)?;
    set_text(runtime, error, "syscall", syscall)?;
    if let Some(path) = tls_socket_path(runtime, net_root)? {
        set_text(runtime, error, "path", &path)?;
    }
    if let Some(errno) = errno {
        set_number(runtime, error, "errno", errno)?;
    }
    queue_net_method(runtime, shared_state, net_root, "destroy", &[error])?;
    runtime.release_root(error);
    Ok(())
}

/// The negated errno and the Node code of an OS error.
fn os_error_code(error: &std::io::Error) -> (Option<f64>, String) {
    let errno = error.raw_os_error().map(|errno| -f64::from(errno));
    let code = errno
        .map(crate::modules::util_system_error_shared_vm::system_error_name)
        .unwrap_or_else(|| "EIO".to_owned());
    (errno, code)
}

/// Whether a socket is a raw native stream: it has a reader or a pending request.
fn is_raw_socket(shared_state: &Rc<RefCell<SharedNodeState>>, socket: u64) -> bool {
    shared_state
        .borrow()
        .native
        .stream
        .readers
        .contains_key(&socket)
        || shared_state
            .borrow()
            .native
            .stream
            .requests
            .iter()
            .any(|(_, pending)| pending.socket == socket)
}

/// A raw stream's error fails its pending requests; a failed read is delivered with its status.
fn deliver_raw_error(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    error: &std::io::Error,
    syscall: &str,
) -> Result<(), String> {
    let status = errno_status(error, libc::EIO);
    cancel_native_requests(runtime, program, shared_state, socket, status)?;
    if syscall == "read" {
        queue_native_read(runtime, shared_state, socket, None, status)?;
    }
    Ok(())
}

/// A TLS stack's transport error is recorded on the TLS context, and the socket's
/// `tlsSocketTransportError` runs on the next tick.
fn queue_tls_transport_error(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: u64,
    net_root: RootId,
    stack: &openssl::error::ErrorStack,
) -> Result<(), String> {
    shared_state
        .borrow_mut()
        .modules
        .tls_contexts
        .armed_mut()
        .transport_errors
        .push_back((socket, stack.clone()));
    // Only an encrypted socket fails with a TLS stack, and encrypting one
    // marks this operation (`net_shared_vm::encrypt`).
    let callback = runtime
        .host_function(
            const { crate::host::shared_vm::static_operation("tlsSocketTransportError") },
        )
        .map_err(|error| error.to_string())?;
    let receiver = runtime.root(
        runtime
            .rooted_value(net_root)
            .ok_or("TLS error socket unavailable")?,
    );
    let id = runtime.root(Value::number(socket as f64));
    shared_state
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(SharedCallback {
            execution: None,
            callback,
            receiver,
            args: vec![id],
        });
    Ok(())
}
