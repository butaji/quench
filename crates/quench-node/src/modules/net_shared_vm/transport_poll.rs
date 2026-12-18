//! The shared TCP and local-socket transport's event pump: each turn it flushes the writes,
//! ends and destroys the sockets queued, then delivers the transport's events to the public
//! `net` objects and native stream handles that own them.

#[path = "transport_poll/accept.rs"]
mod accept;
#[path = "transport_poll/events.rs"]
mod events;
#[path = "transport_poll/native.rs"]
mod native;
#[path = "transport_poll/net_queue.rs"]
mod net_queue;
#[path = "transport_poll/transport_error.rs"]
mod transport_error;

use crate::host::node_host::NetServerPhase;
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::net_shared_vm;
use events::deliver_event;
use net_queue::{
    emit_net_server_events, net_socket_error_with_code, queue_net_event, queue_write_callback,
    set_bool, set_number, set_text,
};
use quench_runtime::{RootId, Runtime};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

#[inline(never)]
pub(crate) fn poll(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<SharedNodeState>>,
) -> Result<bool, String> {
    if is_quiescent(runtime, shared_state) {
        return Ok(false);
    }
    let (pending_writes, pending_ends, pending_destroys) = {
        let host = runtime.host_mut();
        (
            std::mem::take(&mut host.net_pending_writes),
            std::mem::take(&mut host.net_pending_ends),
            std::mem::take(&mut host.net_pending_destroys),
        )
    };
    flush_pending_writes(runtime, shared_state, pending_writes, pending_ends)?;
    let destroyed = detach_destroyed(shared_state, pending_destroys);
    for (socket, callbacks, server, was_connected) in destroyed {
        finish_destroyed_socket(
            runtime,
            shared_state,
            socket,
            callbacks,
            server,
            was_connected,
        )?;
    }
    let events = {
        let mut host = shared_state.borrow_mut();
        net_shared_vm::poll(&mut host.tcp)
    };
    let mut progressed = emit_net_server_events(runtime, shared_state)?;
    for event in events {
        progressed |= deliver_event(runtime, program, shared_state, event)?;
    }
    Ok(progressed)
}

/// Whether teardown has a socket or endpoint to release. Without one `cleanup` changes nothing.
pub(crate) fn has_teardown_work(shared_state: &Rc<RefCell<SharedNodeState>>) -> bool {
    let state = shared_state.borrow();
    !(state.net.sockets.is_empty()
        && state.net.closing_sockets.is_empty()
        && state.tcp.is_quiescent())
}

/// Whether the pump has nothing queued: no pending commands, no native servers and a quiescent
/// transport. Zero capacity also proves emptiness, while the general path still releases
/// allocated empty command buffers as before.
pub(crate) fn is_quiescent(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
) -> bool {
    let host = runtime.host_mut();
    let state = shared_state.borrow();
    host.net_pending_writes.capacity() == 0
        && host.net_pending_ends.capacity() == 0
        && host.net_pending_destroys.capacity() == 0
        && state.net.servers.is_empty()
        && state.tcp.is_quiescent()
}

/// Writes and ends to connected sockets go to the transport now; the rest wait in the pending
/// queues until their sockets connect.
fn flush_pending_writes(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    pending_writes: Vec<(u64, Vec<u8>, bool)>,
    pending_ends: Vec<(u64, bool)>,
) -> Result<(), String> {
    if pending_writes.is_empty() && pending_ends.is_empty() {
        return Ok(());
    }
    let mut host = shared_state.borrow_mut();
    let mut deferred_writes = Vec::new();
    let mut deferred_ends = Vec::new();
    for (socket, bytes, raw) in pending_writes {
        if net_shared_vm::is_connected(&host.tcp, socket) {
            net_shared_vm::write_with_completion(&mut host.tcp, socket, &bytes, raw)?;
        } else if host.net.sockets.contains_key(socket) {
            deferred_writes.push((socket, bytes, raw));
        }
    }
    for (socket, raw) in pending_ends {
        if net_shared_vm::is_connected(&host.tcp, socket) {
            net_shared_vm::end(&mut host.tcp, socket, raw)?;
        } else if host.net.sockets.contains_key(socket) {
            deferred_ends.push((socket, raw));
        }
    }
    drop(host);
    let host = runtime.host_mut();
    host.net_pending_writes.extend(deferred_writes);
    host.net_pending_ends.extend(deferred_ends);
    Ok(())
}

/// Removes the destroyed sockets from the live tables. Each yields the roots its completion
/// needs: its write callbacks, the server it closed, and whether it had connected.
fn detach_destroyed(
    shared_state: &Rc<RefCell<SharedNodeState>>,
    pending_destroys: Vec<(u64, bool)>,
) -> Vec<(RootId, VecDeque<RootId>, Option<RootId>, bool)> {
    let mut host = shared_state.borrow_mut();
    pending_destroys
        .into_iter()
        .filter_map(|(socket_id, was_connected)| {
            let socket = host.net.sockets.remove(socket_id)?;
            host.net.closing_sockets.insert(socket_id, socket.root);
            let closed_server = socket.parent_server.and_then(|server_id| {
                let closed = host.net.servers.get_mut(server_id).is_some_and(|server| {
                    server.connections.remove(&socket_id);
                    server.phase == NetServerPhase::Closing && server.connections.is_empty()
                });
                closed
                    .then(|| {
                        host.net
                            .servers
                            .remove(server_id)
                            .map(|server| server.root)
                    })
                    .flatten()
            });
            Some((
                socket.root,
                socket.write_callbacks,
                closed_server,
                was_connected,
            ))
        })
        .collect()
}

/// Completes a destroyed socket: its unfinished writes fail, and the server it closed emits
/// `close`. The socket root transfers to the close-completion projection.
fn finish_destroyed_socket(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: RootId,
    callbacks: VecDeque<RootId>,
    server: Option<RootId>,
    was_connected: bool,
) -> Result<(), String> {
    if !callbacks.is_empty() {
        fail_pending_writes(runtime, shared_state, socket, callbacks, was_connected)?;
    }
    if let Some(server) = server {
        queue_net_event(runtime, shared_state, server, "close", &[])?;
        runtime.release_root(server);
    }
    Ok(())
}

/// Runs the write callbacks of a destroyed socket with its error.
fn fail_pending_writes(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
    socket: RootId,
    callbacks: VecDeque<RootId>,
    was_connected: bool,
) -> Result<(), String> {
    // Destruction has already delivered its stream error. Completing
    // a canceled write reports its callback error without emitting
    // another error from the writable half of this Duplex.
    let key = runtime.string_rooted("_writableState");
    let writable = runtime
        .get_property_rooted(socket, key)
        .map_err(|error| error.to_string())?;
    runtime.release_root(key);
    set_bool(runtime, writable, "errorEmitted", true)?;
    runtime.release_root(writable);
    let error = destroyed_write_error(runtime, was_connected)?;
    for callback in callbacks {
        queue_write_callback(runtime, shared_state, callback, Some(error));
    }
    runtime.release_root(error);
    Ok(())
}

/// The error of a destroyed socket's pending writes: ECANCELED once connected, else a
/// closed-before-connect error.
fn destroyed_write_error(
    runtime: &mut Runtime<NodeHost>,
    was_connected: bool,
) -> Result<RootId, String> {
    if !was_connected {
        return net_socket_error_with_code(
            runtime,
            "Socket closed before the connection was established",
            crate::modules::codes::SOCKET_CLOSED_BEFORE_CONNECTION.as_str(),
        );
    }
    let error = net_socket_error_with_code(runtime, "write ECANCELED", "ECANCELED")?;
    set_text(runtime, error, "syscall", "write")?;
    #[cfg(unix)]
    set_number(runtime, error, "errno", -f64::from(libc::ECANCELED))?;
    Ok(error)
}

pub(crate) fn cleanup(
    runtime: &mut Runtime<NodeHost>,
    shared_state: &Rc<RefCell<SharedNodeState>>,
) {
    let roots = {
        let mut host = shared_state.borrow_mut();
        let mut roots = Vec::new();
        for socket in host.net.sockets.values_mut() {
            roots.extend(socket.write_callbacks.drain(..));
        }
        roots.extend(host.net.closing_sockets.drain().map(|(_, root)| root));
        net_shared_vm::cleanup(&mut host.tcp);
        roots
    };
    for root in roots {
        runtime.release_root(root);
    }
}
