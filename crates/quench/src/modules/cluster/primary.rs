//! The primary side (Node's `internal/cluster/primary`): `fork`, the workers map, worker
//! lifecycle events, and the servers it listens on for its workers.
use super::{
    assign, function, next_tick, number, process, route, send, text, with_state, Pending,
    ListenState, SharedServer, FORWARDED_ARGUMENTS, SCHED_NONE, SCHED_RR,
};
use crate::host::shared_vm::{marked_operation, MarkedOperation};
use crate::modules::js::{call_method, emit, get, set, Context};
use quench_runtime::{RootId, RootedError};

#[path = "primary/servers.rs"]
mod servers;
#[path = "primary/workers.rs"]
mod workers;

use servers::{distribute, handoff, query_server, remove_from_server};
pub(crate) use servers::{round_robin_connection, round_robin_error, round_robin_listening};
pub(crate) use workers::{
    disconnect, disconnected_all_tick, worker_destroy, worker_disconnect, worker_disconnected,
    worker_exit,
};

pub(super) const WORKER_METHODS: [(&str, MarkedOperation); 2] = [
    (
        "disconnect",
        marked_operation!("clusterPrimaryWorkerDisconnect"),
    ),
    ("destroy", marked_operation!("clusterPrimaryWorkerDestroy")),
];

pub(super) fn install(c: &mut Context<'_>, cluster: RootId) -> Result<(), RootedError> {
    let no = c.boolean(false);
    let yes = c.boolean(true);
    for (name, value) in [("isWorker", no), ("isMaster", yes), ("isPrimary", yes)] {
        set(c, cluster, name, value)?;
    }
    let workers = c.object_rooted()?;
    set(c, cluster, "workers", workers)?;
    let settings = c.object_rooted()?;
    set(c, cluster, "settings", settings)?;
    let none = c.number(SCHED_NONE);
    set(c, cluster, "SCHED_NONE", none)?;
    let round_robin = c.number(SCHED_RR);
    set(c, cluster, "SCHED_RR", round_robin)?;
    let policy = c.number(super::default_policy());
    set(c, cluster, "schedulingPolicy", policy)?;
    let undefined = c.undefined();
    let setup = function(
        c,
        crate::host::shared_vm::operation!("clusterSetupPrimary"),
        "setupPrimary",
        undefined,
    )?;
    set(c, cluster, "setupPrimary", setup)?;
    set(c, cluster, "setupMaster", setup)?;
    for (name, operation) in [
        ("fork", marked_operation!("clusterFork")),
        ("disconnect", marked_operation!("clusterDisconnect")),
    ] {
        let method = function(c, operation.id(), name, undefined)?;
        set(c, cluster, name, method)?;
    }
    Ok(())
}

fn cluster(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    super::module(c)
}

/// `cluster.setupPrimary([settings])`.
/// The `process.argv` entries before a worker's own arguments: the executable and the script.
const ARGV_PREFIX: usize = 2;

pub(crate) fn setup_primary(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let cluster = cluster(c)?;
    let process = process(c)?;
    let settings = c.object_rooted()?;
    let argv = get(c, process, "argv")?;
    let arguments = call_method(c, argv, "slice", &[])?;
    let shift = get(c, arguments, "shift")?;
    for _ in 0..ARGV_PREFIX {
        c.call_rooted(shift, arguments, &[])?;
    }
    set(c, settings, "args", arguments)?;
    let exec = get(c, argv, "1")?;
    set(c, settings, "exec", exec)?;
    let exec_argv = get(c, process, "execArgv")?;
    set(c, settings, "execArgv", exec_argv)?;
    let silent = c.boolean(false);
    set(c, settings, "silent", silent)?;
    let current = get(c, cluster, "settings")?;
    assign(c, settings, current)?;
    if let Some(options) = args
        .first()
        .copied()
        .filter(|options| c.is_object_rooted(*options).unwrap_or(false))
    {
        assign(c, settings, options)?;
    }
    set(c, cluster, "settings", settings)?;
    freeze_policy(c, cluster)?;
    let event = c.string_rooted("setup");
    let emit = get(c, cluster, "emit")?;
    next_tick(c, emit, cluster, &[event, settings])?;
    Ok(c.undefined())
}

/// The first setup freezes the scheduling policy the primary's servers are opened under.
fn freeze_policy(c: &mut Context<'_>, cluster: RootId) -> Result<(), RootedError> {
    let first = with_state(c, |state| !std::mem::replace(&mut state.initialized, true));
    if first {
        let policy = get(c, cluster, "schedulingPolicy")?;
        let policy = number(c, policy).unwrap_or(SCHED_RR);
        with_state(c, |state| state.policy_frozen = Some(policy));
    }
    Ok(())
}

/// `cluster.fork([env])`.
pub(crate) fn fork(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    setup_primary(c, undefined, &[])?;
    let cluster = cluster(c)?;
    let id = with_state(c, |state| {
        state.next_id += 1;
        state.next_id
    });
    let environment = worker_environment(c, id, args)?;
    let settings = get(c, cluster, "settings")?;
    let options = child_options(c, settings, environment)?;
    let child = spawn_child(c, settings, options)?;
    let worker = construct_worker(c, cluster, id, child)?;
    attach_worker_listeners(c, worker, child)?;
    register_worker(c, cluster, id, worker)?;
    Ok(worker)
}

/// The environment a forked worker starts with: the primary's, the caller's overrides, and
/// the worker's unique id.
fn worker_environment(
    c: &mut Context<'_>,
    id: u32,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let process = process(c)?;
    let environment = c.object_rooted()?;
    let parent_environment = get(c, process, "env")?;
    assign(c, environment, parent_environment)?;
    if let Some(extra) = args
        .first()
        .copied()
        .filter(|extra| c.is_object_rooted(*extra).unwrap_or(false))
    {
        assign(c, environment, extra)?;
    }
    let unique = c.string_rooted(&id.to_string());
    set(c, environment, super::WORKER_ID_VARIABLE, unique)?;
    Ok(environment)
}

/// The options a worker's `child_process.fork` gets: the primary's worker settings, the
/// worker's environment and the primary's exec arguments.
fn child_options(
    c: &mut Context<'_>,
    settings: RootId,
    environment: RootId,
) -> Result<RootId, RootedError> {
    let options = c.object_rooted()?;
    for name in [
        "cwd",
        "serialization",
        "silent",
        "windowsHide",
        "stdio",
        "gid",
        "uid",
    ] {
        let value = get(c, settings, name)?;
        set(c, options, name, value)?;
    }
    set(c, options, "env", environment)?;
    let exec_argv = get(c, settings, "execArgv")?;
    let exec_argv = call_method(c, exec_argv, "slice", &[])?;
    set(c, options, "execArgv", exec_argv)?;
    Ok(options)
}

/// `child_process.fork(exec, args, options)`: the worker's process.
fn spawn_child(
    c: &mut Context<'_>,
    settings: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let exec = get(c, settings, "exec")?;
    let arguments = get(c, settings, "args")?;
    let child_process = crate::host::shared_vm::commonjs::child_process_module(c)?;
    call_method(c, child_process, "fork", &[exec, arguments, options])
}

/// `new cluster.Worker({ id, process })`.
fn construct_worker(
    c: &mut Context<'_>,
    cluster: RootId,
    id: u32,
    child: RootId,
) -> Result<RootId, RootedError> {
    let constructor = get(c, cluster, "Worker")?;
    let worker_options = c.object_rooted()?;
    let id_value = c.number(f64::from(id));
    set(c, worker_options, "id", id_value)?;
    set(c, worker_options, "process", child)?;
    c.construct_rooted(constructor, constructor, &[worker_options])
}

/// The worker's `message` and the child's `exit`, `disconnect` and `internalMessage`
/// events, each routed to its primary handler.
fn attach_worker_listeners(
    c: &mut Context<'_>,
    worker: RootId,
    child: RootId,
) -> Result<(), RootedError> {
    for (target, event, operation, method) in [
        (
            worker,
            "message",
            marked_operation!("clusterPrimaryWorkerMessage"),
            "on",
        ),
        (
            child,
            "exit",
            marked_operation!("clusterPrimaryWorkerExit"),
            "once",
        ),
        (
            child,
            "disconnect",
            marked_operation!("clusterPrimaryWorkerDisconnected"),
            "once",
        ),
        (
            child,
            "internalMessage",
            marked_operation!("clusterPrimaryInternalMessage"),
            "on",
        ),
    ] {
        let listener = function(c, operation.id(), "", worker)?;
        let event = c.string_rooted(event);
        call_method(c, target, method, &[event, listener])?;
    }
    Ok(())
}

/// Records a forked worker in the primary's map and in `cluster.workers`, then emits `fork`.
fn register_worker(
    c: &mut Context<'_>,
    cluster: RootId,
    id: u32,
    worker: RootId,
) -> Result<(), RootedError> {
    let retained = c.retain(worker)?;
    with_state(c, |state| state.workers.insert(id, retained));
    let workers = get(c, cluster, "workers")?;
    let key = c.string_rooted(&id.to_string());
    c.set_property_rooted(workers, key, worker, workers)?;
    let emit = get(c, cluster, "emit")?;
    let event = c.string_rooted("fork");
    next_tick(c, emit, cluster, &[event, worker])?;
    Ok(())
}

/// The worker a listener was made for (its data), and its id.
fn worker(c: &mut Context<'_>) -> Result<(u32, RootId), RootedError> {
    let worker = c.host_function_data()?;
    let id = get(c, worker, "id")?;
    Ok((number(c, id).unwrap_or_default() as u32, worker))
}

/// A worker's `message`, re-emitted on the cluster with the worker first.
pub(crate) fn worker_message(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (_, worker) = worker(c)?;
    let cluster = cluster(c)?;
    let mut arguments = vec![worker];
    arguments.extend(args.iter().copied().take(FORWARDED_ARGUMENTS));
    emit(c, cluster, "message", &arguments)?;
    Ok(c.undefined())
}

/// A worker's internal message: a handoff answer, an acknowledgement, or one of Node's acts.
pub(crate) fn internal_message(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (id, worker) = worker(c)?;
    let undefined = c.undefined();
    let Some((message, _, pending)) = route(c, args)? else {
        return Ok(undefined);
    };
    if let Some(Pending::Handoff {
        key,
        worker: target,
        socket,
    }) = pending
    {
        handoff_answer(c, message, &key, target, socket)?;
        return Ok(undefined);
    }
    let act = text(c, message, "act")?.unwrap_or_default();
    match act.as_str() {
        "online" => worker_online(c, worker)?,
        "exitedAfterDisconnect" => acknowledge_exit(c, worker, message)?,
        "listening" => worker_listening(c, worker, message)?,
        "queryServer" => query_server(c, id, worker, message)?,
        "close" => {
            if let Some(key) = text(c, message, "key")? {
                remove_from_server(c, &key, id)?;
            }
        }
        _ => {}
    }
    Ok(undefined)
}

/// A worker's answer to a connection the primary handed it: the worker's own socket is
/// destroyed when it accepted, else the connection goes to another worker; then the worker
/// takes its next one.
fn handoff_answer(
    c: &mut Context<'_>,
    message: RootId,
    key: &str,
    target: u32,
    socket: RootId,
) -> Result<(), RootedError> {
    let accepted = get(c, message, "accepted")?;
    if c.truthy_rooted(accepted)? {
        call_method(c, socket, "destroy", &[])?;
    } else {
        distribute(c, key, socket)?;
    }
    c.release_root(socket);
    handoff(c, key, target)
}

/// A worker's `online` act: its state, then `online` on the worker and the cluster.
fn worker_online(c: &mut Context<'_>, worker: RootId) -> Result<(), RootedError> {
    let state = c.string_rooted("online");
    set(c, worker, "state", state)?;
    emit(c, worker, "online", &[])?;
    let cluster = cluster(c)?;
    emit(c, cluster, "online", &[worker])?;
    Ok(())
}

/// A worker's `listening` act: its address info, then `listening` on the worker and cluster.
fn worker_listening(
    c: &mut Context<'_>,
    worker: RootId,
    message: RootId,
) -> Result<(), RootedError> {
    let info = c.object_rooted()?;
    for name in ["addressType", "address", "port", "fd"] {
        let value = get(c, message, name)?;
        set(c, info, name, value)?;
    }
    let state = c.string_rooted("listening");
    set(c, worker, "state", state)?;
    emit(c, worker, "listening", &[info])?;
    let cluster = cluster(c)?;
    emit(c, cluster, "listening", &[worker, info])?;
    Ok(())
}

/// A worker's `exitedAfterDisconnect` act: it is marked, and its sequence acknowledged.
fn acknowledge_exit(
    c: &mut Context<'_>,
    worker: RootId,
    message: RootId,
) -> Result<(), RootedError> {
    let yes = c.boolean(true);
    set(c, worker, "exitedAfterDisconnect", yes)?;
    let process = get(c, worker, "process")?;
    let sequence = get(c, message, "seq")?;
    send(c, process, &[("ack", sequence)], None, None)?;
    Ok(())
}
