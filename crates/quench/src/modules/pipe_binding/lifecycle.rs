//! Pipe teardown: `close` marks the endpoint closing and schedules `onclose`, the table
//! entry is detached once the close has run, and closed identities are answered here.
use super::writes::queue_write_context;
use super::{id, WriteRequest};
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::ipc_pipe::Pipe;
use crate::modules::js::{node_state, Context};
use quench_runtime::{RootId, RootedError, Runtime};
use std::{cell::RefCell, os::unix::net::UnixListener, path::PathBuf, rc::Rc};

/// What a closing endpoint hands over: its owner, pipe, listener and bound path.
type Closing = (
    RootId,
    Option<Pipe<WriteRequest>>,
    Option<UnixListener>,
    Option<PathBuf>,
);

pub(crate) fn close(
    c: &mut Context<'_>,
    r: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let shared = node_state(c);
    let Some((owner, pipe, listener, path)) = begin_close(&shared, id) else {
        return Ok(c.undefined());
    };
    cancel_writes(c, owner, pipe)?;
    drop(listener);
    if let Some(path) = path {
        let _ = std::fs::remove_file(path);
    }
    let key = crate::modules::net_reference_shared_vm::onclose_symbol(c)?;
    store_onclose(c, owner, key, args)?;
    queue_close_callback(c, &shared, owner, id, key)?;
    Ok(c.undefined())
}

/// Marks the endpoint closing and takes its pipe, listener and bound path. `None` when the
/// endpoint is unknown or already closing.
fn begin_close(shared: &Rc<RefCell<SharedNodeState>>, id: u64) -> Option<Closing> {
    let mut state = shared.borrow_mut();
    let entry = state.native.pipe.entries.get_mut(&id)?;
    if !entry.liveness.begin_closing() {
        return None;
    }
    Some((
        entry.owner,
        entry.pipe.take(),
        entry.bound_listener.take(),
        entry.bound_path.take(),
    ))
}

/// Cancels the pipe's queued writes, each completing with `ECANCELED`.
fn cancel_writes(
    c: &mut Context<'_>,
    owner: RootId,
    pipe: Option<Pipe<WriteRequest>>,
) -> Result<(), RootedError> {
    if let Some(mut pipe) = pipe {
        for completion in pipe.close() {
            queue_write_context(c, owner, completion.request, -libc::ECANCELED)?;
        }
    }
    Ok(())
}

/// The close callback, when given and callable, becomes the owner's `onclose`.
fn store_onclose(
    c: &mut Context<'_>,
    owner: RootId,
    key: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    if let Some(callback) = args.first() {
        if c.is_callable_rooted(*callback)? {
            c.set_property_rooted(owner, key, *callback, owner)?;
        }
    }
    Ok(())
}

/// Queues the `onclose` invocation on the owner's next tick, retaining what it needs.
fn queue_close_callback(
    c: &mut Context<'_>,
    shared: &Rc<RefCell<SharedNodeState>>,
    owner: RootId,
    id: u64,
    key: RootId,
) -> Result<(), RootedError> {
    let callback = c.undefined();
    let invocation = crate::modules::shared_event_loop::SharedCallback {
        execution: Some(crate::modules::shared_event_loop::CallbackExecution {
            lifetime: crate::modules::shared_event_loop::CallbackLifetime::Operation,
            optional_callback: Some(c.retain(key)?),
            id,
            resource: c.retain(owner)?,
        }),
        callback: c.retain(callback)?,
        receiver: c.retain(owner)?,
        args: Vec::new(),
    };
    shared
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(invocation);
    Ok(())
}

/// The shared Operation tail owns native identity through callback and after hooks.
pub(crate) fn detach(runtime: &mut Runtime<NodeHost>, id: u64) {
    let shared = runtime.host_mut().shared_state();
    let entry = {
        let mut state = shared.borrow_mut();
        if state
            .native
            .pipe
            .entries
            .get(&id)
            .is_some_and(|e| e.liveness.is_closing())
        {
            state.native.pipe.entries.remove(&id)
        } else {
            None
        }
    };
    if let Some(entry) = entry {
        runtime.release_root(entry.owner);
    }
}

pub(crate) fn is_closed(state: &SharedNodeState, id: u64) -> bool {
    !state.native.pipe.entries.contains_key(&id)
}
