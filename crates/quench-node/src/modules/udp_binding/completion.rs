//! Completed sends and closes of a UDP wrapper: the callbacks a finished send or a closing socket
//! queues onto the next tick, and the poll that finds them.

use super::lifecycle::{copy_root, deliver_read, retire_dead_brands, retire_dead_identities};
use super::*;
use crate::host::NodeHost;
use quench_runtime::{Runtime, Value};

/// The status and byte count a send callback receives.
fn send_args(runtime: &mut Runtime<NodeHost>, status: i32, size: usize) -> Vec<RootId> {
    vec![
        runtime.root(Value::number(f64::from(status))),
        runtime.root(Value::number(size as f64)),
    ]
}

fn queued_send(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
    token: SendToken,
    size: usize,
    status: i32,
) -> Result<(), String> {
    runtime.release_root(token.handle);
    let id = token
        .resource
        .get()
        .expect("admitted async UDP send owns context");
    if !token.callback {
        crate::modules::async_hooks_shared_vm::complete_runtime_context(runtime, id);
        token.resource.set(None);
        runtime.release_root(token.request);
        return Ok(());
    }
    let resource = copy_root(runtime, token.request)?;
    let callback = runtime
        .host_function(operation!("udpDeliverSend"))
        .map_err(|e| e.to_string())?;
    let args = send_args(runtime, status, size);
    shared.borrow_mut().scheduler.queue_shared_next_tick(
        crate::modules::shared_event_loop::SharedCallback {
            execution: Some(
                crate::modules::shared_event_loop::CallbackExecution::operation(None, id, resource),
            ),
            callback,
            receiver: token.request,
            args,
        },
    );
    Ok(())
}
/// The errno-style status of a completed send: zero on success.
fn send_status(result: std::io::Result<usize>) -> i32 {
    result.err().map_or(0, |e| errno_status(&e, libc::EIO))
}

pub(crate) fn poll(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
) -> Result<bool, String> {
    retire_dead_identities(runtime, shared);
    retire_dead_brands(runtime, shared);
    let mut sends = Vec::new();
    let mut reads = Vec::new();
    {
        let mut state = shared.borrow_mut();
        for (&id, socket) in state.modules.udp.endpoints.iter_mut() {
            if let Some((token, size, result)) = socket.io.poll_send() {
                sends.push((token, size, result));
            }
            if let Some(handle) = socket.reader {
                match socket.io.receive() {
                    Ok(Some((bytes, address))) => reads.push((id, handle, Ok((bytes, address)))),
                    Ok(None) => {}
                    Err(error) => {
                        socket.io.recv_stop();
                        reads.push((id, handle, Err(error)));
                    }
                }
            }
        }
    }
    let progressed = !sends.is_empty() || !reads.is_empty();
    for (token, size, result) in sends {
        queued_send(runtime, shared, token, size, send_status(result))?;
    }
    for (id, handle, result) in reads {
        deliver_read(runtime, shared, id, handle, result)?;
    }
    Ok(progressed)
}
pub(crate) fn queue_close(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
) -> Result<bool, String> {
    let Some(Closed::WaitingNativeClose { handle, pending }) =
        shared.borrow_mut().modules.udp.closed.remove(&id)
    else {
        return Ok(false);
    };
    for pending in pending {
        queued_send(
            runtime,
            shared,
            pending.token,
            pending.bytes.len(),
            -libc::ECANCELED,
        )?;
    }
    let Some(receiver) = handle else {
        crate::modules::async_hooks_shared_vm::complete_runtime_context(runtime, id);
        return Ok(true);
    };
    queue_handle_close(runtime, shared, id, receiver)?;
    Ok(true)
}

fn queue_handle_close(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
    receiver: RootId,
) -> Result<(), String> {
    let mut state = shared.borrow_mut();
    state.modules.udp.closed.insert(id, Closed::Dispatching);
    let resource = copy_root(runtime, receiver)?;
    let symbol = state
        .net
        .handle_onclose_symbol
        .ok_or("UDP shared close symbol missing")?;
    drop(state);
    let optional_callback = Some(copy_root(runtime, symbol)?);
    let callback = runtime.root(Value::UNDEFINED);
    shared.borrow_mut().scheduler.queue_shared_next_tick(
        crate::modules::shared_event_loop::SharedCallback {
            execution: Some(
                crate::modules::shared_event_loop::CallbackExecution::operation(
                    optional_callback,
                    id,
                    resource,
                ),
            ),
            callback,
            receiver,
            args: vec![],
        },
    );
    Ok(())
}
