//! Parks a crypto job's poll until its worker finishes, and queues its completion callback.
use super::super::shared_event_loop::{SharedCallback, SharedImmediateOwner};
use super::*;
use crate::host::shared_vm::operation;

/// Parks the job's `poll` until the pool notifies a completion (`park_shared_native_immediate`),
/// or queues its `complete` when `completion` is set. A completion releases the job's running
/// resource once its callback owns the destruction.
pub(super) fn queue(
    c: &mut Context<'_>,
    data: RootId,
    completion: bool,
) -> Result<(), RootedError> {
    let callback = queued_callback(c, data, completion)?;
    let shared = node_state(c);
    let id = shared
        .borrow_mut()
        .scheduler
        .reserve_shared_immediate_id()
        .ok_or_else(|| RootedError::host("Crypto completion IDs exhausted"))?;
    let resource = completion
        .then(|| completed_resource(c, data))
        .transpose()?;
    let (callback, receiver) = queued_roots(c, callback)?;
    let execution = resource_execution(c, resource, callback, receiver)?;
    let queued = SharedCallback {
        execution,
        callback,
        receiver,
        args: Vec::new(),
    };
    {
        let scheduler = &mut shared.borrow_mut().scheduler;
        if completion {
            scheduler.queue_shared_immediate(id, SharedImmediateOwner::Host, queued);
        } else {
            scheduler.park_shared_native_immediate(id, queued);
        }
    }
    if let Some((_, resource_id)) = resource {
        release_resource(c, resource_id);
    }
    Ok(())
}
/// The function a queued job runs: its `complete` when `completion` is set, else its `poll`.
fn queued_callback(
    c: &mut Context<'_>,
    data: RootId,
    completion: bool,
) -> Result<RootId, RootedError> {
    c.host_function_with_data(
        if completion {
            operation!("cryptoSecretJobComplete")
        } else {
            operation!("cryptoSecretJobPoll")
        },
        data,
    )
}
/// Retains the queued callback and an `undefined` receiver; a failed receiver retain releases the callback.
fn queued_roots(c: &mut Context<'_>, callback: RootId) -> Result<(RootId, RootId), RootedError> {
    let callback = c.retain(callback)?;
    let undefined = c.undefined();
    match c.retain(undefined) {
        Ok(receiver) => Ok((callback, receiver)),
        Err(error) => {
            c.release_root(callback);
            Err(error)
        }
    }
}
/// The job and the async id of a completion, which its callback runs under.
fn completed_resource(c: &mut Context<'_>, data: RootId) -> Result<(RootId, u64), RootedError> {
    let job = get(c, data, "0")?;
    let record = get(c, data, "1")?;
    let id = get(c, record, "asyncId")?;
    let id = c.to_number(id)? as u64;
    Ok((job, id))
}
/// The execution a completion queues with its job's resource, releasing the queued
/// callback and receiver when the resource cannot be retained.
fn resource_execution(
    c: &mut Context<'_>,
    resource: Option<(RootId, u64)>,
    callback: RootId,
    receiver: RootId,
) -> Result<Option<super::super::shared_event_loop::CallbackExecution>, RootedError> {
    let Some((job, id)) = resource else {
        return Ok(None);
    };
    let resource = match c.retain(job) {
        Ok(root) => root,
        Err(error) => {
            c.release_root(callback);
            c.release_root(receiver);
            return Err(error);
        }
    };
    Ok(Some(super::super::shared_event_loop::CallbackExecution {
        lifetime: crate::modules::shared_event_loop::CallbackLifetime::Operation,
        optional_callback: None,
        id,
        resource,
    }))
}
/// Drops the running-resource record of an async id, releasing its job identity.
fn release_resource(c: &mut Context<'_>, id: u64) {
    let shared = node_state(c);
    let index = shared
        .borrow()
        .crypto_secret_jobs
        .resources
        .iter()
        .position(|r| r.id == id);
    if let Some(index) = index {
        let resource = shared
            .borrow_mut()
            .crypto_secret_jobs
            .resources
            .remove(index);
        c.release_host_weak_root(resource.identity);
    }
}
