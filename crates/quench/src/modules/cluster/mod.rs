//! `node:cluster`: a primary forks worker processes over the child-process IPC channel
//! and shares listening servers with them, distributing connections round-robin
//! (`SCHED_RR`) or handing each worker the listening handle (`SCHED_NONE`).
//!
//! Which side a process is follows Node: a process started with `NODE_UNIQUE_ID` is a
//! worker ([`child`]), any other the primary ([`primary`]). Both speak Node's internal
//! `NODE_CLUSTER` messages, where a reply names the `seq` it acknowledges.
pub(crate) mod child;
pub(crate) mod primary;

use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::event_target_shared_vm::{
    Attrs, Member, Method, MethodData, install_members,
};
use crate::modules::js::{Context, call_method, get, node_state, number_option, set};
use quench_runtime::{RootId, RootedError};
use quench_runtime::dense_map::FlatMap;
use std::collections::{HashMap, VecDeque};

/// The environment variable naming a worker's id (Node's cluster child marker).
pub(crate) const WORKER_ID_VARIABLE: &str = "NODE_UNIQUE_ID";
const COMMAND: &str = "NODE_CLUSTER";
/// Node's scheduling policies.
/// The `(message, handle)` arguments a worker's IPC event carries to its listeners.
const FORWARDED_ARGUMENTS: usize = 2;
const SCHED_NONE: f64 = 1.0;
const SCHED_RR: f64 = 2.0;
const POLICY_VARIABLE: &str = "NODE_CLUSTER_SCHED_POLICY";

/// What an acknowledgement of a sent message resumes.
pub(crate) enum Pending {
    /// A worker's `queryServer`: the server waiting for the primary's reply.
    QueryServer { server: RootId, message: RootId },
    /// A worker's `exitedAfterDisconnect`: disconnect once acknowledged.
    Disconnect,
    /// A round-robin connection handed to a worker.
    Handoff {
        key: String,
        worker: u32,
        socket: RootId,
    },
}

/// Whether a shared server's listening handle is bound. A round-robin server binds on the
/// primary when its first worker asks for it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ListenState {
    #[default]
    Pending,
    Listening,
}

/// A listening server the primary shares, by Node's handle key.
pub(crate) struct SharedServer {
    /// The primary's server (round-robin) or bare listening handle (shared).
    owner: RootId,
    round_robin: bool,
    workers: Vec<u32>,
    /// Workers whose add waits for the server to listen: (worker, queryServer message).
    waiting: Vec<(u32, RootId)>,
    listen: ListenState,
    /// Round-robin connections not yet handed off, and workers ready for one.
    connections: VecDeque<RootId>,
    free: VecDeque<u32>,
}

#[derive(Default)]
pub(crate) struct State {
    sequence: u32,
    pending: FlatMap<u32, Pending>,
    module: Option<RootId>,
    worker_prototype: Option<RootId>,
    // Primary.
    next_id: u32,
    initialized: bool,
    policy_frozen: Option<f64>,
    workers: FlatMap<u32, RootId>,
    servers: HashMap<String, SharedServer>,
    disconnect_callbacks: Vec<RootId>,
    // Worker.
    worker: Option<RootId>,
    worker_servers: HashMap<String, RootId>,
    indexes: HashMap<String, (usize, Vec<usize>)>,
}

fn with_state<T>(c: &mut Context<'_>, f: impl FnOnce(&mut State) -> T) -> T {
    let shared = node_state(c);
    let mut shared = shared.borrow_mut();
    f(&mut shared.modules.cluster)
}

fn function(
    c: &mut Context<'_>,
    operation: quench_runtime::HostFunctionId,
    name: &str,
    data: RootId,
) -> Result<RootId, RootedError> {
    c.host_function_named_with_data(operation, name, data)
}

fn process(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process module is not initialized"))
}

fn next_tick(
    c: &mut Context<'_>,
    callback: RootId,
    receiver: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    super::shared_event_loop::queue_next_tick(c, callback, receiver, args)
}

/// Whether this process is a cluster worker (the module's side).
pub(crate) fn is_worker() -> bool {
    std::env::var_os(WORKER_ID_VARIABLE).is_some()
}

/// Whether this process has set itself up as a cluster worker (`_setupWorker` ran).
pub(crate) fn worker_active(c: &mut Context<'_>) -> bool {
    with_state(c, |state| state.worker.is_some())
}

pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(module) = with_state(c, |state| state.module) {
        return Ok(module);
    }
    let events = crate::host::shared_vm::commonjs::events_module(c)?;
    let cluster = c.construct_rooted(events, events, &[])?;
    let worker = worker_class(c, events)?;
    set(c, cluster, "Worker", worker)?;
    if is_worker() {
        child::install(c, cluster)?;
    } else {
        primary::install(c, cluster)?;
    }
    let cluster = c.retain(cluster)?;
    with_state(c, |state| state.module = Some(cluster));
    Ok(cluster)
}

/// The scheduling policy Node derives from `NODE_CLUSTER_SCHED_POLICY` and the platform.
fn default_policy() -> f64 {
    match std::env::var(POLICY_VARIABLE).as_deref() {
        Ok("rr") => SCHED_RR,
        Ok("none") => SCHED_NONE,
        _ if cfg!(windows) => SCHED_NONE,
        _ => SCHED_RR,
    }
}

/// The methods each side gives `Worker.prototype`.
const SHARED_METHODS: [(&str, MarkedOperation); 4] = [
    ("kill", marked_operation!("clusterWorkerKill")),
    ("send", marked_operation!("clusterWorkerSend")),
    ("isDead", marked_operation!("clusterWorkerIsDead")),
    ("isConnected", marked_operation!("clusterWorkerIsConnected")),
];

/// Node's `internal/cluster/worker`: an EventEmitter over its process.
fn worker_class(c: &mut Context<'_>, events: RootId) -> Result<RootId, RootedError> {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("clusterWorker"),
        "Worker",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    let emitter_prototype = get(c, events, "prototype")?;
    c.set_prototype_rooted(prototype, emitter_prototype)?;
    c.set_prototype_rooted(constructor, events)?;
    let undefined = c.undefined();
    let side: &[(&str, MarkedOperation)] = if is_worker() {
        &child::WORKER_METHODS
    } else {
        &primary::WORKER_METHODS
    };
    let members: Vec<Member> = SHARED_METHODS
        .iter()
        .chain(side)
        .map(|&(name, operation)| Member::Method(Method::named(name, operation, MethodData::Capture(0))))
        .collect();
    install_members(c, prototype, &members, Attrs::HIDDEN, &[undefined])?;
    let prototype = c.retain(prototype)?;
    with_state(c, |state| state.worker_prototype = Some(prototype));
    Ok(constructor)
}

/// `new Worker({ id, process, state })`.
pub(crate) fn worker_construct(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let receiver = construct_receiver(c, this)?;
    let events = crate::host::shared_vm::commonjs::events_module(c)?;
    c.call_rooted(events, receiver, &[])?;
    let undefined = c.undefined();
    let options = args
        .first()
        .copied()
        .filter(|options| c.is_object_rooted(*options).unwrap_or(false));
    set(c, receiver, "exitedAfterDisconnect", undefined)?;
    let state = option_field(c, options, undefined, "state")?;
    let state = if c.truthy_rooted(state)? {
        state
    } else {
        c.string_rooted("none")
    };
    set(c, receiver, "state", state)?;
    let id = option_field(c, options, undefined, "id")?;
    let id = number_option(c, id).map_or(0.0, |id| f64::from(id as i32));
    let id = c.number(id);
    set(c, receiver, "id", id)?;
    let process = option_field(c, options, undefined, "process")?;
    if c.truthy_rooted(process)? {
        set(c, receiver, "process", process)?;
        forward_process_events(c, process, receiver)?;
    }
    Ok(receiver)
}

/// The object a `Worker` is constructed into: `this` under `new`, else a fresh object over the prototype.
fn construct_receiver(c: &mut Context<'_>, this: RootId) -> Result<RootId, RootedError> {
    match c.new_target_rooted() {
        Some(_) => Ok(this),
        None => {
            let prototype = with_state(c, |state| state.worker_prototype)
                .ok_or_else(|| RootedError::host("cluster Worker prototype missing"))?;
            let object = c.object_rooted()?;
            c.set_prototype_rooted(object, prototype)?;
            Ok(object)
        }
    }
}

/// A field of the `Worker` options, or undefined when the constructor got no options.
fn option_field(
    c: &mut Context<'_>,
    options: Option<RootId>,
    undefined: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    match options {
        Some(options) => get(c, options, name),
        None => Ok(undefined),
    }
}

/// Forwards the process's `error` and `message` events to the worker.
fn forward_process_events(
    c: &mut Context<'_>,
    process: RootId,
    receiver: RootId,
) -> Result<(), RootedError> {
    for (event, operation) in [
        ("error", marked_operation!("clusterWorkerForwardError")),
        ("message", marked_operation!("clusterWorkerForwardMessage")),
    ] {
        let forward = function(c, operation.id(), "", receiver)?;
        let event = c.string_rooted(event);
        call_method(c, process, "on", &[event, forward])?;
    }
    Ok(())
}

fn forward(c: &mut Context<'_>, event: &str, args: &[RootId]) -> Result<RootId, RootedError> {
    let worker = c.host_function_data()?;
    let event = c.string_rooted(event);
    let mut arguments = vec![event];
    arguments.extend(args.iter().copied().take(FORWARDED_ARGUMENTS));
    call_method(c, worker, "emit", &arguments)
}

pub(crate) fn worker_forward_error(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    forward(c, "error", args)
}

pub(crate) fn worker_forward_message(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    forward(c, "message", args)
}

pub(crate) fn worker_kill(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    call_method(c, this, "destroy", args)
}

pub(crate) fn worker_send(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let process = get(c, this, "process")?;
    call_method(c, process, "send", args)
}

pub(crate) fn worker_is_dead(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let process = get(c, this, "process")?;
    let mut dead = false;
    for name in ["exitCode", "signalCode"] {
        let value = get(c, process, name)?;
        dead |= !c
            .rooted_value(value)
            .is_some_and(|value| value.is_null() || value.is_undefined());
    }
    Ok(c.boolean(dead))
}

pub(crate) fn worker_is_connected(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let process = get(c, this, "process")?;
    get(c, process, "connected")
}

/// Node's `sendHelper`: a `NODE_CLUSTER` message with the next `seq`, its handle, and
/// what its acknowledgement resumes.
fn send(
    c: &mut Context<'_>,
    target: RootId,
    fields: &[(&str, RootId)],
    handle: Option<RootId>,
    pending: Option<Pending>,
) -> Result<bool, RootedError> {
    let connected = get(c, target, "connected")?;
    if !c.truthy_rooted(connected)? {
        return Ok(false);
    }
    let message = c.object_rooted()?;
    let command = c.string_rooted(COMMAND);
    set(c, message, "cmd", command)?;
    for (name, value) in fields {
        set(c, message, name, *value)?;
    }
    let sequence = with_state(c, |state| {
        let sequence = state.sequence;
        state.sequence += 1;
        if let Some(pending) = pending {
            state.pending.insert(sequence, pending);
        }
        sequence
    });
    let sequence = c.number(f64::from(sequence));
    set(c, message, "seq", sequence)?;
    let sent = match handle {
        Some(handle) => {
            let options = c.object_rooted()?;
            let keep = c.boolean(true);
            set(c, options, "keepOpen", keep)?;
            call_method(c, target, "send", &[message, handle, options])?
        }
        None => call_method(c, target, "send", &[message])?,
    };
    c.truthy_rooted(sent)
}

/// Copy a message's own enumerable fields onto `target` (`{ ...message }`).
fn assign(c: &mut Context<'_>, target: RootId, source: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    let assign = get(c, object, "assign")?;
    c.call_rooted(assign, object, &[target, source])?;
    Ok(())
}

/// Node's `internal(worker, cb)`: a `NODE_CLUSTER` message, routed to the callback its
/// `ack` names or to the side's handler.
fn route(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<Option<(RootId, Option<RootId>, Option<Pending>)>, RootedError> {
    let Some(message) = args
        .first()
        .copied()
        .filter(|message| c.is_object_rooted(*message).unwrap_or(false))
    else {
        return Ok(None);
    };
    let command = get(c, message, "cmd")?;
    if c.string_text(command)?.as_deref() != Some(COMMAND) {
        return Ok(None);
    }
    let ack = get(c, message, "ack")?;
    let pending = match number_option(c, ack) {
        Some(ack) => with_state(c, |state| state.pending.remove(&(ack as u32))),
        None => None,
    };
    Ok(Some((message, args.get(1).copied(), pending)))
}

/// A worker's `id` property, the key the primary's tables index it by (`0` when not a number).
pub(crate) fn worker_id(c: &mut Context<'_>, worker: RootId) -> Result<u32, RootedError> {
    let id = get(c, worker, "id")?;
    Ok(number_option(c, id).unwrap_or_default() as u32)
}

fn text(c: &mut Context<'_>, object: RootId, name: &str) -> Result<Option<String>, RootedError> {
    let value = get(c, object, name)?;
    c.string_text(value)
}
