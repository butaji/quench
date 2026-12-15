//! `worker_threads` and the global `MessageChannel`/`MessagePort`/`BroadcastChannel`.
//!
//! A channel is two process-wide endpoints (`ports`); each VM keeps the ports it holds in
//! its `State`, and a transferred port's endpoint moves with the message that carries it.
//! A broadcast channel is a lone endpoint subscribed under its name: a message posted to
//! one is delivered to every other endpoint of that name in the process. Messages are
//! structured-serialized (`quench_runtime::SerializedValue`), so they cross between heaps
//! on different threads. A `Worker` runs a complete Node environment on its own thread
//! (`thread`). The event loop delivers port messages, port closure and worker lifecycle
//! events through `messagingDrain`, one event per call (`delivery`). The JavaScript classes
//! are `api`'s.

mod api;
#[path = "broadcast_bus.rs"]
mod broadcast_bus;
#[path = "delivery.rs"]
mod delivery;
mod ports;
mod thread;
#[path = "workers.rs"]
mod workers;

#[cfg(feature = "native-execution")]
pub(crate) const NATIVE_ENTRY_UNAVAILABLE: &str =
    "native worker entry is not linked into this image";

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::handle_state::{Liveness, RefState};
use crate::host::NodeHost;
use crate::modules::js::{Context, node_state};
pub(crate) use api::{
    broadcast_close, broadcast_constructor, broadcast_inspect, broadcast_name,
    broadcast_post_message, broadcast_ref, broadcast_unref, channel_constructor,
    get_environment_data, handler_get, handler_set, message_event_constructor, message_event_field,
    move_message_port_to_context, port_close, port_constructor, port_has_ref, port_listener_hook,
    port_post_message, port_ref, port_start, port_unref, post_message_to_thread,
    receive_message_on_port, set_environment_data, worker_constructor, worker_forward,
    worker_getter, worker_not_running, worker_post_message, worker_ref, worker_resolve_exit,
    worker_resource_has_ref, worker_terminate, worker_terminate_callback, worker_unref,
};
use broadcast_bus::{broadcast, subscribe, unsubscribe};
pub(crate) use delivery::drain;
use ports::{Endpoint, Message};
use quench_runtime::{RootId, RootedError};
use std::collections::BTreeMap;
use std::sync::Arc;
pub(crate) use thread::{WorkerContext, capture_error, capture_fatal};
use workers::{set_worker_referenced, start_worker, terminate_worker, worker_exited};

/// Whether a port delivers messages. A port starts when it is listened to and stays started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum PortStart {
    #[default]
    Idle,
    Started,
}

impl PortStart {
    fn start(&mut self) {
        *self = Self::Started;
    }

    fn is_started(self) -> bool {
        matches!(self, Self::Started)
    }
}

/// A port this VM holds: its endpoint and its JavaScript object, retained while open.
struct LocalPort {
    endpoint: Arc<Endpoint>,
    object: RootId,
    started: PortStart,
    referenced: RefState,
    /// Closing here; the 'close' event is still due.
    liveness: Liveness,
    /// The name a broadcast channel's endpoint is subscribed under.
    broadcast: Option<String>,
}

/// A worker this VM started, until its 'exit' has been delivered.
struct LocalWorker {
    control: Arc<thread::WorkerControl>,
    object: RootId,
    referenced: RefState,
    online_delivered: bool,
}

/// Per-VM messaging state.
#[derive(Default)]
pub(crate) struct State {
    ports: BTreeMap<u64, LocalPort>,
    workers: Vec<LocalWorker>,
    next_port: u64,
    /// The classes `api::build` makes, built once per VM.
    api: Option<RootId>,
    /// Set when this VM is a worker.
    pub(crate) context: Option<WorkerContext>,
}

impl State {
    /// Forget guest handles when the VM heap is replaced; endpoints close with their ports.
    pub(crate) fn reset(&mut self) {
        for port in std::mem::take(&mut self.ports).into_values() {
            port.endpoint.close();
        }
        self.workers.clear();
        self.api = None;
    }

    /// Whether this VM is a worker thread's.
    pub(crate) fn is_worker(&self) -> bool {
        self.context.is_some()
    }

    fn has_work(&self) -> bool {
        self.ports.values().any(|port| {
            port.liveness.is_closing()
                || (port.started.is_started() && (port.referenced.has_ref() || port.endpoint.has_messages()))
                || (port.referenced.has_ref() && port.endpoint.peer_closed())
        }) || self.workers.iter().any(|worker| worker.referenced.has_ref())
            || self
                .context
                .as_ref()
                .is_some_and(|context| context.control.terminating())
    }
}

fn state(c: &mut Context<'_>) -> std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>> {
    node_state(c)
}

/// The API, once something built it (`api`).
fn built_api(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    state(c)
        .borrow()
        .modules
        .messaging
        .api
        .ok_or_else(|| RootedError::host("worker_threads API is not built"))
}

/// The messaging API object, built on first use.
fn api(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(api) = state(c).borrow().modules.messaging.api {
        return Ok(api);
    }
    let api = api::build(c)?;
    let api = c.retain(api)?;
    state(c).borrow_mut().modules.messaging.api = Some(api);
    Ok(api)
}

/// `MessagePort`/`MessageChannel`/`BroadcastChannel` global initializer (a lazy global group).
pub(crate) fn initialize_globals(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    for name in crate::modules::events_shared_vm::MESSAGING_GLOBALS {
        let class = api::global_class(c, name)?;
        let key = c.string_rooted(name);
        install_members(
            c,
            global,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::HIDDEN,
            &[class],
        )?;
    }
    Ok(c.undefined())
}

/// Register `endpoint` as a port of this VM and return its new JavaScript object.
fn adopt(c: &mut Context<'_>, endpoint: Arc<Endpoint>) -> Result<RootId, RootedError> {
    let id = register(c, endpoint, None)?;
    let object = api::create_port(c, id)?;
    c.require_transfer_rooted(object)?;
    let retained = c.retain(object)?;
    if let Some(port) = state(c).borrow_mut().modules.messaging.ports.get_mut(&id) {
        port.object = retained;
    }
    Ok(object)
}

/// Add `endpoint` to this VM's port table under a new id, waking this event loop on its work.
fn register(
    c: &mut Context<'_>,
    endpoint: Arc<Endpoint>,
    broadcast: Option<String>,
) -> Result<u64, RootedError> {
    let wake = crate::modules::napi::wake_signal()
        .map_err(|error| RootedError::host(error.to_string()))?;
    endpoint.attach_wake(wake);
    let placeholder = c.undefined();
    let shared = state(c);
    let mut shared = shared.borrow_mut();
    shared.modules.messaging.next_port += 1;
    let id = shared.modules.messaging.next_port;
    let referenced = broadcast.is_some();
    let port = LocalPort {
        endpoint,
        object: placeholder,
        started: if referenced {
            PortStart::Started
        } else {
            PortStart::Idle
        },
        referenced: RefState::from(referenced),
        liveness: Liveness::Open,
        broadcast,
    };
    shared.modules.messaging.ports.insert(id, port);
    shared.poll_on(crate::host::node_host::PollSlot::Worker, poll);
    Ok(id)
}

fn with_port(c: &mut Context<'_>, id: u64, update: impl FnOnce(&mut LocalPort)) {
    if let Some(port) = state(c).borrow_mut().modules.messaging.ports.get_mut(&id) {
        update(port);
    }
}

fn data_clone_error(c: &mut Context<'_>, message: &str) -> RootedError {
    crate::modules::clone_shared_vm::data_clone_exception(c, message)
}

/// A transfer list that moves nothing.
fn no_transfers() -> api::Transfers {
    api::Transfers {
        buffers: Vec::new(),
        ports: Vec::new(),
    }
}

/// Reject a transfer list that names the sending port, repeats a port, or names a port
/// already closed or detached.
fn validate_transfer_ports(
    c: &mut Context<'_>,
    ports: &[(RootId, u64)],
    source: Option<u64>,
) -> Result<(), RootedError> {
    for (index, (_, id)) in ports.iter().enumerate() {
        if Some(*id) == source {
            return Err(data_clone_error(c, "Transfer list contains source port"));
        }
        if ports[..index].iter().any(|(_, other)| other == id) {
            return Err(data_clone_error(
                c,
                "Transfer list contains duplicate MessagePort",
            ));
        }
        let usable = state(c)
            .borrow()
            .modules
            .messaging
            .ports
            .get(id)
            .is_some_and(|port| port.liveness.is_open());
        if !usable {
            return Err(data_clone_error(
                c,
                "MessagePort in transfer list is already detached",
            ));
        }
    }
    Ok(())
}

/// Remove the transferred ports from this VM; their endpoints travel with the message.
fn detach_ports(c: &mut Context<'_>, ports: Vec<(RootId, u64)>) -> Vec<Arc<Endpoint>> {
    let mut endpoints = Vec::with_capacity(ports.len());
    for (_, id) in ports {
        let port = state(c)
            .borrow_mut()
            .modules
            .messaging
            .ports
            .remove(&id)
            .expect("validated transferred port");
        c.release_root(port.object);
        endpoints.push(port.endpoint);
    }
    endpoints
}

/// Serialize a message with its transfers; transferred ports leave this VM. `source` is
/// the sending port, which may not transfer itself.
fn serialize(
    c: &mut Context<'_>,
    value: RootId,
    transfers: api::Transfers,
    source: Option<u64>,
) -> Result<Message, RootedError> {
    let api::Transfers { buffers, ports } = transfers;
    validate_transfer_ports(c, &ports, source)?;
    let objects: Vec<RootId> = ports.iter().map(|(object, _)| *object).collect();
    let value = c
        .serialize_rooted(value, &buffers, &objects)
        .map_err(|error| crate::modules::clone_shared_vm::as_dom_exception(c, error))?;
    Ok(Message {
        value,
        ports: detach_ports(c, ports),
    })
}

/// Deserialize `message` into this VM, adopting its transferred ports. Returns the value
/// and the new port objects.
fn deserialize(
    c: &mut Context<'_>,
    message: Message,
) -> Result<(RootId, Vec<RootId>), RootedError> {
    let mut ports = Vec::with_capacity(message.ports.len());
    for endpoint in message.ports {
        ports.push(adopt(c, endpoint)?);
    }
    let value = c.deserialize_rooted(message.value, &ports)?;
    Ok((value, ports))
}

/// Two entangled ports of this VM.
fn channel(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let (first, second) = Endpoint::channel();
    Ok((adopt(c, first)?, adopt(c, second)?))
}

/// Send `value` from port `id` to its peer.
fn post(
    c: &mut Context<'_>,
    id: u64,
    value: RootId,
    transfers: api::Transfers,
) -> Result<(), RootedError> {
    let message = serialize(c, value, transfers, Some(id))?;
    let endpoint = state(c)
        .borrow()
        .modules
        .messaging
        .ports
        .get(&id)
        .filter(|port| port.liveness.is_open())
        .map(|port| port.endpoint.clone());
    if let Some(endpoint) = endpoint {
        endpoint.send(message);
    }
    Ok(())
}

/// `receiveMessageOnPort`: the next queued message as `{ message }`, or undefined.
fn receive(c: &mut Context<'_>, id: u64) -> Result<RootId, RootedError> {
    let endpoint = state(c)
        .borrow()
        .modules
        .messaging
        .ports
        .get(&id)
        .map(|port| port.endpoint.clone());
    let Some(message) = endpoint.and_then(|endpoint| endpoint.receive()) else {
        return Ok(c.undefined());
    };
    let (value, _) = deserialize(c, message)?;
    let result = c.object_rooted()?;
    c.assign_named_property_rooted(result, "message", value)?;
    Ok(result)
}

/// The `worker_threads` exports for this VM.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let worker = state(c)
        .borrow_mut()
        .modules
        .messaging
        .context
        .as_mut()
        .map(|context| {
            (
                context.thread_id,
                context.parent.take(),
                context.data.take(),
                context.environment.take(),
            )
        });
    let facts = match worker {
        Some((thread_id, parent, data, environment)) => {
            worker_thread_facts(c, thread_id, parent, data, environment)?
        }
        None => main_thread_facts(c),
    };
    api::module(c, facts)
}

/// The facts of a worker thread's `worker_threads`: its id, parent port and workerData,
/// and the parent's environment data, which it inherits.
fn worker_thread_facts(
    c: &mut Context<'_>,
    thread_id: u64,
    parent: Option<Arc<Endpoint>>,
    data: Option<Message>,
    environment: Option<Message>,
) -> Result<api::ThreadFacts, RootedError> {
    let parent_port = match parent {
        Some(endpoint) => adopt(c, endpoint)?,
        None => c.null(),
    };
    let data = match data {
        Some(message) => deserialize(c, message)?.0,
        None => c.undefined(),
    };
    if let Some(environment) = environment {
        let inherited = deserialize(c, environment)?.0;
        api::adopt_environment(c, inherited)?;
    }
    Ok(api::ThreadFacts {
        is_main: false,
        thread_id,
        parent_port,
        data,
    })
}

/// The facts of the main thread's `worker_threads`: no parent, no workerData.
fn main_thread_facts(c: &mut Context<'_>) -> api::ThreadFacts {
    let null = c.null();
    api::ThreadFacts {
        is_main: true,
        thread_id: 0,
        parent_port: null,
        data: null,
    }
}

pub(crate) fn has_work(
    shared_state: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
) -> bool {
    shared_state.borrow().modules.messaging.has_work()
}

/// Event-loop source: deliver pending messaging events; `true` when any ran.
pub(crate) fn poll(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    if !has_work(shared_state) {
        return Ok(false);
    }
    crate::modules::process_shared_vm::deliver_each(
        runtime,
        program,
        crate::host::shared_vm::operation!("messagingDrain"),
    )
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        use crate::host::startup_snapshot::require_quiescent;
        let Self {
            ports,
            workers,
            next_port,
            api,
            context,
        } = self;
        require_quiescent(
            ports.is_empty() && workers.is_empty() && context.is_none(),
            "a message port",
        )?;
        next_port.snap(writer)?;
        api.snap(writer)
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.next_port = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.api = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}
