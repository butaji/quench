//! Event-loop delivery: picks the next pending port or worker event and dispatches it to
//! JavaScript, one event per `messagingDrain` call.

use super::*;

/// What the event loop delivers next.
enum Delivery {
    Message(RootId, Message),
    Close(u64, RootId),
    WorkerOnline(RootId),
    WorkerOutput(RootId, bool, Vec<u8>),
    WorkerError(RootId, thread::Failure),
    WorkerExit(usize, i32),
    Terminate,
}

fn next_delivery(state: &mut State) -> Option<Delivery> {
    if state
        .context
        .as_ref()
        .is_some_and(|context| context.control.terminating())
    {
        return Some(Delivery::Terminate);
    }
    next_port_delivery(state).or_else(|| next_worker_delivery(&mut state.workers))
}

fn next_port_delivery(state: &State) -> Option<Delivery> {
    for (id, port) in state.ports.iter() {
        if port.started.is_started() && port.liveness.is_open() {
            if let Some(message) = port.endpoint.receive() {
                return Some(Delivery::Message(port.object, message));
            }
        }
        if port.liveness.is_closing() || port.endpoint.peer_closed() {
            return Some(Delivery::Close(id, port.object));
        }
    }
    None
}

fn next_worker_delivery(workers: &mut [LocalWorker]) -> Option<Delivery> {
    for (index, worker) in workers.iter_mut().enumerate() {
        if !worker.online_delivered && worker.control.is_online() {
            worker.online_delivered = true;
            return Some(Delivery::WorkerOnline(worker.object));
        }
        if let Some((stderr, bytes)) = worker.control.take_output() {
            return Some(Delivery::WorkerOutput(worker.object, stderr, bytes));
        }
        if let Some(failure) = worker.control.take_error() {
            return Some(Delivery::WorkerError(worker.object, failure));
        }
        if let Some(code) = worker.control.take_exit() {
            return Some(Delivery::WorkerExit(index, code));
        }
    }
    None
}

/// `messagingDrain`: deliver one event; `true` when one ran.
pub(crate) fn drain(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let delivery = next_delivery(&mut state(c).borrow_mut().modules.messaging);
    let Some(delivery) = delivery else {
        return Ok(c.boolean(false));
    };
    deliver(c, delivery)?;
    Ok(c.boolean(true))
}

fn deliver(c: &mut Context<'_>, delivery: Delivery) -> Result<(), RootedError> {
    match delivery {
        Delivery::Message(port, message) => deliver_message(c, port, message),
        Delivery::Close(id, port) => deliver_close(c, id, port),
        Delivery::WorkerOnline(worker) => api::worker_event(c, worker, api::WorkerEvent::Online),
        Delivery::WorkerOutput(worker, stderr, bytes) => deliver_output(c, worker, stderr, bytes),
        Delivery::WorkerError(worker, failure) => deliver_worker_error(c, worker, failure),
        Delivery::WorkerExit(index, code) => deliver_worker_exit(c, index, code),
        Delivery::Terminate => Err(terminate_thread(c)),
    }
}

fn deliver_message(c: &mut Context<'_>, port: RootId, message: Message) -> Result<(), RootedError> {
    let (value, ports) = deserialize(c, message)?;
    let ports = c.array_rooted(&ports)?;
    api::dispatch_message(c, port, value, ports)
}

fn deliver_close(c: &mut Context<'_>, id: u64, port: RootId) -> Result<(), RootedError> {
    let removed = state(c).borrow_mut().modules.messaging.ports.remove(id);
    let Some(removed) = removed else {
        return Ok(());
    };
    removed.endpoint.close();
    let result = api::dispatch_close(c, port);
    c.release_root(removed.object);
    result
}

fn deliver_output(
    c: &mut Context<'_>,
    worker: RootId,
    stderr: bool,
    bytes: Vec<u8>,
) -> Result<(), RootedError> {
    let chunk = crate::modules::buffer_shared_vm::from_vec(c, bytes)?;
    api::worker_event(c, worker, api::WorkerEvent::Output { stderr, chunk })
}

fn deliver_worker_error(
    c: &mut Context<'_>,
    worker: RootId,
    failure: thread::Failure,
) -> Result<(), RootedError> {
    let error = match failure {
        thread::Failure::Thrown(value) => c.deserialize_rooted(value, &[])?,
        thread::Failure::Message(message) => c.error_rooted(&message)?,
    };
    api::worker_event(c, worker, api::WorkerEvent::Error(error))
}

fn deliver_worker_exit(c: &mut Context<'_>, index: usize, code: i32) -> Result<(), RootedError> {
    let worker = state(c)
        .borrow_mut()
        .modules
        .messaging
        .workers
        .remove(index);
    let result = api::worker_event(c, worker.object, api::WorkerEvent::Exit(code));
    c.release_root(worker.object);
    result
}

/// The process exit a terminated worker's VM requests; it ends the event loop with this error.
fn terminate_thread(c: &mut Context<'_>) -> RootedError {
    node_state(c)
        .borrow()
        .process_control
        .request_really_exit(thread::TERMINATED_EXIT_CODE);
    RootedError::host("process.exit")
}
