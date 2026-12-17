//! This VM's table of started workers: lookup by JavaScript object, reference and
//! termination requests, and starting a worker's thread.

use super::*;
use crate::modules::handle_state::RefState;
use crate::modules::js::node_host;

fn find_worker(c: &mut Context<'_>, object: RootId) -> Result<Option<usize>, RootedError> {
    let workers: Vec<RootId> = state(c)
        .borrow()
        .modules
        .messaging
        .workers
        .iter()
        .map(|worker| worker.object)
        .collect();
    for (index, worker) in workers.into_iter().enumerate() {
        if c.strict_equal_rooted(worker, object)? {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

pub(super) fn set_worker_referenced(
    c: &mut Context<'_>,
    worker: RootId,
    referenced: bool,
) -> Result<(), RootedError> {
    if let Some(index) = find_worker(c, worker)? {
        state(c).borrow_mut().modules.messaging.workers[index].referenced =
            RefState::from(referenced);
    }
    Ok(())
}

pub(super) fn terminate_worker(c: &mut Context<'_>, worker: RootId) -> Result<(), RootedError> {
    if let Some(index) = find_worker(c, worker)? {
        state(c).borrow().modules.messaging.workers[index]
            .control
            .request_termination();
    }
    Ok(())
}

pub(super) fn worker_exited(c: &mut Context<'_>, worker: RootId) -> Result<bool, RootedError> {
    Ok(find_worker(c, worker)?.is_none())
}

/// What `new Worker(...)` starts a thread with.
pub(super) struct WorkerStart {
    pub(super) entry: String,
    pub(super) is_eval: bool,
    pub(super) argv: Vec<String>,
    pub(super) exec_argv: Option<Vec<String>>,
    pub(super) env: Vec<(String, String)>,
    pub(super) data: RootId,
    pub(super) transfers: api::Transfers,
    pub(super) environment: RootId,
}

/// The parent's `process.argv[0]` and `process.execArgv`, which a worker inherits unless
/// `new Worker` gives its own.
fn parent_exec_defaults(c: &mut Context<'_>) -> (String, Vec<String>) {
    let shared = state(c);
    let shared = shared.borrow();
    let exec_path = shared
        .process_argv
        .as_slice()
        .first()
        .cloned()
        .unwrap_or_default();
    (exec_path, shared.exec_argv.clone())
}

/// The serialized `workerData` and the parent's environment data a new worker starts with.
fn start_payloads(
    c: &mut Context<'_>,
    data: RootId,
    transfers: api::Transfers,
    environment: RootId,
) -> Result<(Message, Message), RootedError> {
    let data = serialize(c, data, transfers, None)?;
    let environment = serialize(c, environment, no_transfers(), None)?;
    Ok((data, environment))
}

/// Track a started worker, retained by its object, in this VM and wake the event loop to
/// watch it.
fn record_worker(
    c: &mut Context<'_>,
    worker: RootId,
    control: Arc<thread::WorkerControl>,
) -> Result<(), RootedError> {
    let object = c.retain(worker)?;
    let shared = state(c);
    let mut shared = shared.borrow_mut();
    shared.modules.messaging.workers.push(LocalWorker {
        control,
        object,
        referenced: RefState::Referenced,
        online_delivered: false,
    });
    shared.poll_on(crate::host::node_host::PollSlot::Worker, poll);
    Ok(())
}

/// Start `worker`'s thread; returns its thread id and parent-side port.
pub(super) fn start_worker(
    c: &mut Context<'_>,
    worker: RootId,
    start: WorkerStart,
) -> Result<(u64, RootId), RootedError> {
    let WorkerStart {
        entry,
        is_eval,
        argv,
        exec_argv,
        env,
        data,
        transfers,
        environment,
    } = start;
    let (data, environment) = start_payloads(c, data, transfers, environment)?;
    let (parent_side, worker_side) = Endpoint::channel();
    let port = adopt(c, parent_side)?;
    let (exec_path, default_exec_argv) = parent_exec_defaults(c);
    let launch = thread::Launch {
        filename: entry,
        is_eval,
        argv,
        exec_path,
        exec_argv: exec_argv.unwrap_or(default_exec_argv),
        env,
        data,
        environment,
        parent: worker_side,
        mode: c.execution_mode(),
        capabilities: node_host(c).capabilities,
    };
    let (thread_id, control) = thread::spawn(launch).map_err(RootedError::host)?;
    record_worker(c, worker, control)?;
    Ok((thread_id, port))
}
