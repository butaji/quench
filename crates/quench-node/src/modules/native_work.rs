//! Real host work shared by VM isolates; callbacks and guest roots stay on the VM thread.
use crate::modules::native_task_pool::{Completion, Pool};
use quench_runtime::{HostFunctionId, RootId, RootedError};
use quench_stack::lazy::{Fresh, SharedLazy};
use std::sync::Mutex;

/// The process-wide native pool, started by the first submission.
static POOL: SharedLazy<Fresh<Mutex<Pool>>> = SharedLazy::new(());

fn with_pool<R>(use_pool: impl FnOnce(&mut Pool) -> R) -> R {
    let pool = POOL.get(());
    use_pool(&mut pool.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn submit(job: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    with_pool(|pool| pool.submit(job))
}

/// Queues `job` on the process-wide pool; the completion receives its result.
pub(crate) fn submit_completion<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<Completion<T>> {
    with_pool(|pool| pool.submit_completion(job))
}

/// Queues `poll` (the host function `op` of the VM, given `data`) as a worker poll: it runs on
/// the loop's check phase, and the loop waits for a worker's wake instead of spinning on it.
pub(crate) fn queue_poll(
    c: &mut crate::modules::js::Context<'_>,
    op: HostFunctionId,
    data: RootId,
) -> Result<(), RootedError> {
    let poll = c.host_function_with_data(op, data)?;
    let shared = crate::modules::js::node_state(c);
    let id = shared
        .borrow_mut()
        .scheduler
        .reserve_shared_immediate_id()
        .ok_or_else(|| RootedError::host("native work completion identifiers exhausted"))?;
    let callback = c.retain(poll)?;
    let undefined = c.undefined();
    let receiver = c.retain(undefined)?;
    shared.borrow_mut().scheduler.queue_shared_immediate(
        id,
        crate::modules::shared_event_loop::SharedImmediateOwner::Worker,
        crate::modules::shared_event_loop::SharedCallback {
            execution: None,
            callback,
            receiver,
            args: Vec::new(),
        },
    );
    Ok(())
}
