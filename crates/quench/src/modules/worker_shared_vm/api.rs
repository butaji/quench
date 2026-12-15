//! The JavaScript surface of `worker_threads` and the global `MessagePort`, `MessageChannel`
//! and `BroadcastChannel` (lib/internal/worker.js, lib/internal/worker/io.js), over the port
//! transport and worker threads of the parent module.
//!
//! A port is a `NodeEventTarget` whose private slot holds its id in this VM's port table;
//! its listener hook refs and starts it while it has 'message' listeners. A worker is an
//! `EventEmitter` whose private slot holds its record: thread id, parent-side port and
//! stdio streams.

use crate::modules::event_target_shared_vm::{Accessor, AccessorName, MethodData, Attr};
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::state;
use crate::host::shared_vm::{marked_operation, MarkedOperation};
use crate::modules::event_target_shared_vm as events;
use crate::modules::js::{arg, call_method, get, node_state, put, Context};
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::util_shared_vm::{argument_type_error, argument_type_error_with_expected};
use quench_runtime::{RootId, RootedError, ValueType};

#[path = "api/broadcast_channel.rs"]
mod broadcast_channel;
#[path = "api/channels.rs"]
mod channels;
#[path = "api/classes.rs"]
mod classes;
#[path = "api/message_events.rs"]
mod message_events;
#[path = "api/thread_module.rs"]
mod thread_module;
#[path = "api/worker_control.rs"]
mod worker_control;
#[path = "api/worker_thread.rs"]
mod worker_thread;

pub(crate) use broadcast_channel::{
    broadcast_close, broadcast_constructor, broadcast_inspect, broadcast_name,
    broadcast_post_message, broadcast_ref, broadcast_unref,
};
pub(super) use channels::create_port;
pub(crate) use channels::{
    channel_constructor, port_close, port_constructor, port_has_ref, port_listener_hook,
    port_post_message, port_ref, port_start, port_unref, receive_message_on_port,
};
pub(super) use classes::build;
pub(super) use message_events::{dispatch_close, dispatch_message};
pub(crate) use message_events::{
    handler_get, handler_set, message_event_constructor, message_event_field,
};
pub(super) use thread_module::{adopt_environment, global_class, module};
pub(crate) use thread_module::{
    get_environment_data, move_message_port_to_context, post_message_to_thread,
    set_environment_data,
};
pub(super) use worker_control::worker_event;
pub(crate) use worker_control::{
    worker_forward, worker_post_message, worker_ref, worker_resolve_exit, worker_resource_has_ref,
    worker_terminate, worker_terminate_callback, worker_unref,
};
pub(crate) use worker_thread::{worker_constructor, worker_getter, worker_not_running};

/// The members of the per-VM API object.
mod member {
    pub(super) const MESSAGE_PORT: &str = "MessagePort";
    pub(super) const MESSAGE_CHANNEL: &str = "MessageChannel";
    pub(super) const BROADCAST_CHANNEL: &str = "BroadcastChannel";
    pub(super) const WORKER: &str = "Worker";
    pub(super) const MESSAGE_EVENT: &str = "MessageEvent";
    pub(crate) use crate::modules::keys::SLOT;
    /// The private symbol an event's MessageEvent fields live under.
    pub(super) const EVENT_FIELDS: &str = "eventFields";
    /// `setEnvironmentData`'s map.
    pub(super) const ENVIRONMENT: &str = "environment";
    /// The ports' shared listener hook.
    pub(super) const PORT_HOOK: &str = "portHook";
}

/// A worker record's fields.
mod worker {
    pub(super) const THREAD_ID: &str = "threadId";
    pub(crate) use crate::modules::keys::PORT;
    pub(crate) use crate::modules::keys::STDERR;
    pub(crate) use crate::modules::keys::STDOUT;
    pub(super) const REFERENCED: &str = "referenced";
    pub(super) const EXIT: &str = "exit";
}

/// A broadcast channel record's fields.
mod broadcast {
    pub(crate) use crate::modules::keys::NAME;
    pub(crate) use crate::modules::keys::PORT;
}

/// The `MessageEvent` fields `new MessageEvent(type, init)` reads, in its getters' order.
const MESSAGE_EVENT_FIELDS: [&str; 5] = ["data", "origin", "lastEventId", "source", "ports"];

/// An exited worker's `threadId`.
const EXITED_THREAD_ID: f64 = -1.0;

const MAIN_THREAD_NAME: &str = "main";

const WORKER_THREAD_NAME: &str = "WorkerThread";

const SHARE_ENV_KEY: &str = "nodejs.worker_threads.SHARE_ENV";

/// lib/internal/worker.js: a worker filename that is neither absolute nor `./`/`../` relative.
const RELATIVE_PREFIXES: [&str; 4] = ["./", "../", ".\\", "..\\"];

const WORKER_RESOURCE: &str = "WORKER";

const PORT_RESOURCE: &str = "MESSAGEPORT";

const MESSAGE_EVENT_TYPE: &str = "message";

const BROADCAST_CLOSED: &str = "BroadcastChannel is closed.";

const INVALID_STATE_ERROR: &str = "InvalidStateError";

/// The Worker accessors, in Node's order; data is the index.
const WORKER_GETTERS: [&str; 6] = [
    "threadId",
    "threadName",
    "stdin",
    "stdout",
    "stderr",
    "resourceLimits",
];

fn kind(c: &Context<'_>, value: RootId) -> ValueType {
    c.value_type_rooted(value).unwrap_or(ValueType::Undefined)
}

fn is_undefined(c: &Context<'_>, value: RootId) -> bool {
    kind(c, value) == ValueType::Undefined
}

fn is_nullish(c: &Context<'_>, value: RootId) -> bool {
    kind(c, value).is_nullish()
}

fn coded(c: &mut Context<'_>, type_error: bool, code: Code, message: &str) -> RootedError {
    let error = if type_error {
        c.type_error_rooted(message)
    } else {
        c.error_rooted(message)
    };
    let error = error.and_then(|error| {
        if type_error {
            crate::modules::node_errors_shared_vm::decorate_type_error(c, error, code)?;
        } else {
            crate::modules::node_errors_shared_vm::decorate_error(c, error, code)?;
        }
        Ok(error)
    });
    match error {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

/// Methods and accessors on `prototype`: `(name, operation, data)` methods are enumerable
/// as V8 templates make them; accessors as `defineEventHandler` does.
fn methods(
    c: &mut Context<'_>,
    prototype: RootId,
    list: &[(&str, MarkedOperation)],
    enumerable: bool,
) -> Result<(), RootedError> {
    for (name, op) in list {
        let function = c.host_function_named(op.id(), name)?;
        let key = c.string_rooted(name);
        let attrs = if enumerable {
            Attrs::ENUMERABLE
        } else {
            Attrs::HIDDEN
        };
        install_members(
            c,
            prototype,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            attrs,
            &[function],
        )?;
    }
    Ok(())
}

fn accessor(
    c: &mut Context<'_>,
    holder: RootId,
    name: &str,
    getter: MarkedOperation,
    setter: Option<MarkedOperation>,
    data: RootId,
) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    install_members(
        c,
        holder,
        &[Member::Accessor(Accessor {
            key: Key::Rooted(key),
            getter,
            setter,
            getter_data: MethodData::Capture(0),
            setter_data: MethodData::Capture(0),
            naming: AccessorName::Keyed,
        })],
        Attrs::of(&[Attr::Enumerable, Attr::Configurable]),
        &[data],
    )
}

/// `class Sub extends Base`: both chains, and the read-only `prototype` a class has.
fn extend(c: &mut Context<'_>, class: RootId, base: RootId) -> Result<RootId, RootedError> {
    c.set_prototype_rooted(class, base)?;
    let prototype = get(c, class, "prototype")?;
    let base_prototype = get(c, base, "prototype")?;
    c.set_prototype_rooted(prototype, base_prototype)?;
    install_members(
        c,
        class,
        &[Member::Data(Key::Name("prototype"), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[prototype],
    )?;
    Ok(prototype)
}

/// The DOM event family's data, built on first use.
fn events_api(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::events_shared_vm::event_family(c)
}

/// A member of the API, which every port, worker and API function comes from: code that reaches
/// one finds the API built, so the event loop's deliveries link no building of it.
fn member(c: &mut Context<'_>, name: &str) -> Result<RootId, RootedError> {
    let api = super::built_api(c)?;
    get(c, api, name)
}

/// The value `object` keeps in the API's private slot, if any.
fn slot(c: &mut Context<'_>, object: RootId) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(object)? {
        return Ok(None);
    }
    let key = member(c, member::SLOT)?;
    let value = c.get_property_rooted(object, key)?;
    Ok((!is_undefined(c, value)).then_some(value))
}

fn set_slot(c: &mut Context<'_>, object: RootId, value: RootId) -> Result<(), RootedError> {
    let key = member(c, member::SLOT)?;
    install_members(
        c,
        object,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[value],
    )?;
    Ok(())
}

/// `async_hooks` init for a host resource.
fn emit_init(c: &mut Context<'_>, resource: RootId, kind: &str) -> Result<(), RootedError> {
    let shared = node_state(c);
    let id = shared.borrow().async_hooks.identity.allocate_async_id();
    crate::modules::async_hooks_shared_vm::emit_init(c, resource, kind, id)
}

/// A transfer list split into transferred ports (with their ids) and other transferables.
pub(super) struct Transfers {
    pub(super) buffers: Vec<RootId>,
    pub(super) ports: Vec<(RootId, u64)>,
}

/// A worker lifecycle event from the event loop.
pub(super) enum WorkerEvent {
    Online,
    Output { stderr: bool, chunk: RootId },
    Error(RootId),
    Exit(i32),
}

/// What a VM's `worker_threads` module reports about its thread.
pub(super) struct ThreadFacts {
    pub(super) is_main: bool,
    pub(super) thread_id: u64,
    pub(super) parent_port: RootId,
    pub(super) data: RootId,
}
