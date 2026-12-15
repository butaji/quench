//! The worker side (Node's `internal/cluster/child`): `cluster.worker`, and servers that
//! listen through the primary — on the listening handle it sends (shared) or on the
//! connections it hands off (round-robin).
use super::{function, number_option, process, route, send, text, with_state, Pending};
use crate::host::shared_vm::{marked_operation, MarkedOperation};
use crate::modules::js::{call_method, get, set, Context};
use quench_runtime::{RootId, RootedError};

#[path = "child/servers.rs"]
mod servers;

use servers::{connection, listen_on_reply};
pub(crate) use servers::{
    fake_handle_noop, listen, server_address, server_closed, server_listening,
};

pub(super) const WORKER_METHODS: [(&str, MarkedOperation); 2] = [
    (
        "disconnect",
        marked_operation!("clusterChildWorkerDisconnect"),
    ),
    ("destroy", marked_operation!("clusterChildWorkerDestroy")),
];
/// Node's `kNoFailure`.
const NO_FAILURE: f64 = 0.0;

pub(super) fn install(c: &mut Context<'_>, cluster: RootId) -> Result<(), RootedError> {
    let no = c.boolean(false);
    let yes = c.boolean(true);
    for (name, value) in [("isWorker", yes), ("isMaster", no), ("isPrimary", no)] {
        set(c, cluster, name, value)?;
    }
    let null = c.null();
    set(c, cluster, "worker", null)?;
    let undefined = c.undefined();
    let setup = function(
        c,
        crate::host::shared_vm::operation!("clusterSetupWorker"),
        "_setupWorker",
        undefined,
    )?;
    set(c, cluster, "_setupWorker", setup)?;
    Ok(())
}

/// `cluster._setupWorker()`: the worker object over `process`, online.
pub(crate) fn setup_worker(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let cluster = super::module(c)?;
    let process = process(c)?;
    let environment = get(c, process, "env")?;
    let id = get(c, environment, super::WORKER_ID_VARIABLE)?;
    let id = c.to_string(id)?.trim().parse::<f64>().unwrap_or_default();
    let options = c.object_rooted()?;
    let id = c.number(id);
    set(c, options, "id", id)?;
    set(c, options, "process", process)?;
    let online = c.string_rooted("online");
    set(c, options, "state", online)?;
    let constructor = get(c, cluster, "Worker")?;
    let worker = c.construct_rooted(constructor, constructor, &[options])?;
    set(c, cluster, "worker", worker)?;
    let retained = c.retain(worker)?;
    with_state(c, |state| state.worker = Some(retained));
    watch_worker_events(c, process)?;
    let act = c.string_rooted("online");
    send(c, process, &[("act", act)], None, None)?;
    Ok(c.undefined())
}

/// The worker's listeners on `process`: a one-shot `disconnect` and every internal message.
fn watch_worker_events(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let undefined = c.undefined();
    for (event, operation, method) in [
        (
            "disconnect",
            marked_operation!("clusterChildDisconnected"),
            "once",
        ),
        (
            "internalMessage",
            marked_operation!("clusterChildInternalMessage"),
            "on",
        ),
    ] {
        let listener = function(c, operation.id(), "", undefined)?;
        let event = c.string_rooted(event);
        call_method(c, process, method, &[event, listener])?;
    }
    Ok(())
}

fn worker(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    with_state(c, |state| state.worker)
        .ok_or_else(|| RootedError::host("cluster worker is not set up"))
}

fn exit(c: &mut Context<'_>) -> Result<(), RootedError> {
    let process = process(c)?;
    let code = c.number(NO_FAILURE);
    call_method(c, process, "exit", &[code])?;
    Ok(())
}

pub(crate) fn disconnected(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let worker = worker(c)?;
    let event = c.string_rooted("disconnect");
    call_method(c, worker, "emit", &[event])?;
    let exited = get(c, worker, "exitedAfterDisconnect")?;
    if !c.truthy_rooted(exited)? {
        exit(c)?;
    }
    Ok(c.undefined())
}

pub(crate) fn exit_now(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    exit(c)?;
    Ok(c.undefined())
}

/// An internal message from the primary: an acknowledgement, a connection, or `disconnect`.
pub(crate) fn internal_message(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let Some((message, handle, pending)) = route(c, args)? else {
        return Ok(undefined);
    };
    match pending {
        Some(Pending::QueryServer {
            server,
            message: query,
        }) => {
            listen_on_reply(c, server, query, message, handle)?;
            c.release_root(server);
            c.release_root(query);
        }
        Some(Pending::Disconnect) => {
            let process = process(c)?;
            call_method(c, process, "disconnect", &[])?;
        }
        _ => match text(c, message, "act")?.as_deref() {
            Some("newconn") => connection(c, message, handle)?,
            Some("disconnect") => close_servers(c, true)?,
            _ => {}
        },
    }
    Ok(undefined)
}

/// Node's `_disconnect`: close every shared server, then leave the IPC channel (telling
/// the primary first unless it asked).
fn close_servers(c: &mut Context<'_>, primary_initiated: bool) -> Result<(), RootedError> {
    let worker = worker(c)?;
    let yes = c.boolean(true);
    set(c, worker, "exitedAfterDisconnect", yes)?;
    let servers = with_state(c, |state| {
        state.worker_servers.values().copied().collect::<Vec<_>>()
    });
    let counter = c.object_rooted()?;
    let remaining = c.number((servers.len() + 1) as f64);
    set(c, counter, "remaining", remaining)?;
    let primary = c.boolean(primary_initiated);
    set(c, counter, "primary", primary)?;
    let closed = function(
        c,
        crate::host::shared_vm::operation!("clusterChildServerClosed"),
        "",
        counter,
    )?;
    for server in servers {
        call_method(c, server, "close", &[closed])?;
    }
    let undefined = c.undefined();
    c.call_rooted(closed, undefined, &[])?;
    Ok(())
}

pub(crate) fn server_closed_count(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let counter = c.host_function_data()?;
    let remaining = get(c, counter, "remaining")?;
    let remaining = number_option(c, remaining).unwrap_or_default() - 1.0;
    let value = c.number(remaining);
    set(c, counter, "remaining", value)?;
    if remaining == 0.0 {
        let process = process(c)?;
        let primary = get(c, counter, "primary")?;
        if c.truthy_rooted(primary)? {
            call_method(c, process, "disconnect", &[])?;
        } else {
            let act = c.string_rooted("exitedAfterDisconnect");
            send(c, process, &[("act", act)], None, Some(Pending::Disconnect))?;
        }
    }
    Ok(c.undefined())
}

/// `worker.disconnect()` in a worker.
pub(crate) fn worker_disconnect(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = text(c, this, "state")?;
    if !matches!(state.as_deref(), Some("disconnecting" | "destroying")) {
        let disconnecting = c.string_rooted("disconnecting");
        set(c, this, "state", disconnecting)?;
        close_servers(c, false)?;
    }
    Ok(this)
}

/// `worker.destroy()` (and `kill()`) in a worker: leave, then exit.
pub(crate) fn worker_destroy(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    if text(c, this, "state")?.as_deref() == Some("destroying") {
        return Ok(undefined);
    }
    let yes = c.boolean(true);
    set(c, this, "exitedAfterDisconnect", yes)?;
    let process = process(c)?;
    let connected = get(c, process, "connected")?;
    if !c.truthy_rooted(connected)? {
        exit(c)?;
        return Ok(undefined);
    }
    let destroying = c.string_rooted("destroying");
    set(c, this, "state", destroying)?;
    let act = c.string_rooted("exitedAfterDisconnect");
    send(c, process, &[("act", act)], None, Some(Pending::Disconnect))?;
    let leave = function(
        c,
        crate::host::shared_vm::operation!("clusterChildExit"),
        "",
        undefined,
    )?;
    let event = c.string_rooted("disconnect");
    call_method(c, process, "once", &[event, leave])?;
    Ok(undefined)
}
