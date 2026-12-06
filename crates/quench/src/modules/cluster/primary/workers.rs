//! A worker's lifecycle in the primary (Node's worker `exit` and `disconnect` events,
//! `removeWorker` and `cluster.disconnect`): the workers map, the handles a gone worker held,
//! and the callbacks waiting for the last worker.
use super::servers::remove_handles;
use super::*;

/// The signal `worker.destroy()` sends when none is given.
const DEFAULT_SIGNAL: &str = "SIGTERM";

fn exited_flag(c: &mut Context<'_>, worker: RootId) -> Result<(), RootedError> {
    let flag = get(c, worker, "exitedAfterDisconnect")?;
    let flag = c.truthy_rooted(flag)?;
    let flag = c.boolean(flag);
    set(c, worker, "exitedAfterDisconnect", flag)
}

fn connected(c: &mut Context<'_>, worker: RootId) -> Result<bool, RootedError> {
    let connected = call_method(c, worker, "isConnected", &[])?;
    c.truthy_rooted(connected)
}

pub(crate) fn worker_exit(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (id, worker) = worker(c)?;
    if !connected(c, worker)? {
        remove_handles(c, id)?;
        remove_worker(c, id)?;
    }
    exited_flag(c, worker)?;
    let dead = c.string_rooted("dead");
    set(c, worker, "state", dead)?;
    let undefined = c.undefined();
    let code = args.first().copied().unwrap_or(undefined);
    let signal = args.get(1).copied().unwrap_or(undefined);
    emit(c, worker, "exit", &[code, signal])?;
    let cluster = cluster(c)?;
    emit(c, cluster, "exit", &[worker, code, signal])?;
    Ok(undefined)
}

pub(crate) fn worker_disconnected(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (id, worker) = worker(c)?;
    remove_handles(c, id)?;
    let dead = call_method(c, worker, "isDead", &[])?;
    if c.truthy_rooted(dead)? {
        remove_worker(c, id)?;
    }
    exited_flag(c, worker)?;
    let state = c.string_rooted("disconnected");
    set(c, worker, "state", state)?;
    emit(c, worker, "disconnect", &[])?;
    let cluster = cluster(c)?;
    emit(c, cluster, "disconnect", &[worker])?;
    Ok(c.undefined())
}

/// Node's `removeWorker`: the last one gone runs `cluster.disconnect` callbacks.
fn remove_worker(c: &mut Context<'_>, id: u32) -> Result<(), RootedError> {
    let cluster = cluster(c)?;
    let workers = get(c, cluster, "workers")?;
    let key = c.string_rooted(&id.to_string());
    c.delete_property_rooted(workers, key)?;
    let (removed, empty) = with_state(c, |state| {
        (state.workers.remove(&id), state.workers.is_empty())
    });
    if let Some(removed) = removed {
        c.release_root(removed);
    }
    if empty {
        disconnected_all(c)?;
    }
    Ok(())
}

fn disconnected_all(c: &mut Context<'_>) -> Result<(), RootedError> {
    let callbacks = with_state(c, |state| std::mem::take(&mut state.disconnect_callbacks));
    let undefined = c.undefined();
    for callback in callbacks {
        c.call_rooted(callback, undefined, &[])?;
        c.release_root(callback);
    }
    Ok(())
}

/// `cluster.disconnect([callback])`.
pub(crate) fn disconnect(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(callback) = args
        .first()
        .copied()
        .filter(|callback| c.is_callable_rooted(*callback).unwrap_or(false))
    {
        let callback = c.retain(callback)?;
        with_state(c, |state| state.disconnect_callbacks.push(callback));
    }
    let workers = with_state(c, |state| {
        state.workers.values().copied().collect::<Vec<_>>()
    });
    let undefined = c.undefined();
    if workers.is_empty() {
        let fire = function(
            c,
            crate::host::shared_vm::operation!("clusterDisconnectedAll"),
            "",
            undefined,
        )?;
        next_tick(c, fire, undefined, &[])?;
    }
    for worker in workers {
        if connected(c, worker)? {
            call_method(c, worker, "disconnect", &[])?;
        }
    }
    Ok(undefined)
}

pub(crate) fn disconnected_all_tick(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    disconnected_all(c)?;
    Ok(c.undefined())
}

/// `worker.disconnect()` in the primary: ask the worker to close its servers and leave.
pub(crate) fn worker_disconnect(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let yes = c.boolean(true);
    set(c, this, "exitedAfterDisconnect", yes)?;
    let process = get(c, this, "process")?;
    let act = c.string_rooted("disconnect");
    send(c, process, &[("act", act)], None, None)?;
    let id = get(c, this, "id")?;
    let id = number(c, id).unwrap_or_default() as u32;
    remove_handles(c, id)?;
    remove_worker(c, id)?;
    Ok(this)
}

pub(crate) fn worker_destroy(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let process = get(c, this, "process")?;
    let signal = match args.first().copied() {
        Some(signal) if c.truthy_rooted(signal)? => signal,
        _ => c.string_rooted(DEFAULT_SIGNAL),
    };
    call_method(c, process, "kill", &[signal])?;
    Ok(c.undefined())
}
