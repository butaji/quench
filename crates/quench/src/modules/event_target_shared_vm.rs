//! The DOM `Event`, `CustomEvent` and `EventTarget` classes (`lib/internal/event_target.js`).
//!
//! An event's state is one private slot (`EVENT_SLOT`), a target's listeners one private
//! table (`TARGET_SLOT`) from event type to a list root. Each root heads a doubly linked
//! list of listener records in registration order, as Node keeps them: a removed record
//! keeps its `next`, so a dispatch walking the list continues past it, and a listener added
//! during a dispatch is reached unless it follows the record running.
use crate::modules::js::{Context, arg, get, is_nullish, is_undefined, node_state, put};
use quench_runtime::{DescriptorFields, RootId, RootedError};

#[path = "event_target_shared_vm/class.rs"]
mod class;
#[path = "event_target_shared_vm/dispatch.rs"]
mod dispatch;
#[path = "event_target_shared_vm/event.rs"]
mod event;
#[path = "event_target_shared_vm/handler.rs"]
mod handler;
#[path = "event_target_shared_vm/node_target.rs"]
mod node_target;
#[path = "event_target_shared_vm/registration.rs"]
mod registration;
#[path = "event_target_shared_vm/registry.rs"]
mod registry;
#[path = "event_target_shared_vm/target.rs"]
mod target;

pub(crate) use class::install;
pub(crate) use class::{Attrs, Key, WellKnown};
pub(super) use class::{
    Accessor, AttrUpdate, AccessorName, Attr, DataValue, DescriptorSlots, FunctionName, Member, Method, MethodData,
    Shallow, custom_inspect, install_members, install_tag_and_inspect, plain_method,
    plain_method_keyed,
};
pub(super) use dispatch::{dispatch, queue_uncaught};
pub(crate) use dispatch::{
    dispatch_event, hybrid_dispatch, queue_listener_error, rethrow_listener_error,
};
pub(super) use event::trusted_event;
pub(crate) use event::{
    custom_event_constructor, custom_event_detail, event_composed_path, event_constructor,
    event_get, event_init_event, event_inspect, event_is_trusted, event_prevent_default,
    event_set_cancel_bubble, event_set_return_value, event_stop_immediate_propagation,
    event_stop_propagation,
};
pub(crate) use handler::event_handler_invoke;
pub(super) use handler::{event_handler, set_event_handler};
pub(crate) use node_target::{
    initialize_node_target, node_event_target, node_event_target_constructor,
    node_event_target_method,
};
pub(crate) use registration::{add_event_listener, remove_event_listener, signal_remove};
pub(super) use registry::{emit_warning, listeners};
pub(crate) use target::{event_target_constructor, event_target_inspect};
pub(super) use target::{initialize_target, is_event_target};

/// The event group's members (`SharedNodeState::event_targets_api`) naming each private slot.
pub(super) const EVENT_SLOT: &str = "eventSlot";
pub(super) const TARGET_SLOT: &str = "targetSlot";
pub(super) const DETAIL_SLOT: &str = "detailSlot";
/// A target's listener-count hook (`listener_hook`).
pub(super) const LISTENER_HOOK_SLOT: &str = "listenerHookSlot";
/// Constructor `length = 1` descriptor shared across Node host classes.
pub(in crate::modules) const LENGTH_ONE: [Member; 1] =
    [Member::Data(Key::Name("length"), DataValue::Number(1.0))];

/// `Event.NONE` .. `Event.BUBBLING_PHASE`.
const PHASES: [(&str, f64); 4] = [
    ("NONE", 0.0),
    ("CAPTURING_PHASE", 1.0),
    ("AT_TARGET", 2.0),
    ("BUBBLING_PHASE", 3.0),
];
const PHASE_NONE: f64 = 0.0;
const PHASE_AT_TARGET: f64 = 2.0;

/// The arguments a listener call requires: its `type` and `listener`.
const LISTENER_CALL_ARITY: usize = 2;
/// The argument position of a listener call's `options`.
const LISTENER_OPTIONS_ARG: usize = 2;

/// The slot an event's fields live in.
mod field {
    pub(crate) use crate::modules::keys::TYPE;
    pub(super) const BUBBLES: &str = "bubbles";
    pub(super) const CANCELABLE: &str = "cancelable";
    pub(super) const COMPOSED: &str = "composed";
    pub(super) const PREVENTED: &str = "defaultPrevented";
    pub(super) const TIME_STAMP: &str = "timeStamp";
    pub(super) const TRUSTED: &str = "isTrusted";
    pub(crate) use crate::modules::keys::TARGET;
    pub(super) const DISPATCHING: &str = "dispatching";
    pub(super) const PROPAGATION_STOPPED: &str = "propagationStopped";
    pub(super) const STOPPED: &str = "stopped";
    pub(crate) use crate::modules::keys::PASSIVE;
}

/// A listener record's and list root's fields.
mod record {
    pub(crate) use crate::modules::keys::NEXT;
    pub(super) const PREVIOUS: &str = "previous";
    pub(crate) use crate::modules::keys::LISTENER;
    pub(crate) use crate::modules::keys::SIZE;
    pub(super) const ONCE: &str = "once";
    pub(super) const CAPTURE: &str = "capture";
    pub(crate) use crate::modules::keys::PASSIVE;
    pub(super) const RESIST: &str = "resistStopPropagation";
    pub(super) const REMOVED: &str = "removed";
    /// A NodeEventTarget listener, which receives the event's value.
    pub(super) const NODE_STYLE: &str = "nodeStyle";
}

pub(super) fn flag(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    c.truthy_rooted(value)
}

pub(super) fn put_flag(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: bool,
) -> Result<(), RootedError> {
    let value = c.boolean(value);
    put(c, object, name, value)
}

/// An object or a function: not a primitive.
pub(super) fn is_object_like(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    Ok(c.is_object_rooted(value)? || c.is_callable_rooted(value)?)
}

/// The event group's shared data.
pub(super) fn api(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventTarget API missing"))
}

/// The private slot `slot` names on `object`, when `object` carries one.
pub(super) fn slot(
    c: &mut Context<'_>,
    object: RootId,
    slot: &str,
) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(object)? {
        return Ok(None);
    }
    let data = api(c)?;
    let key = get(c, data, slot)?;
    Ok(c.own_property_fields_rooted(object, key)?
        .and_then(|fields| fields.value))
}

pub(super) fn attach_slot(
    c: &mut Context<'_>,
    object: RootId,
    slot: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let data = api(c)?;
    let key = get(c, data, slot)?;
    install_members(
        c,
        object,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[value],
    )?;
    Ok(())
}

/// `ERR_INVALID_THIS`: `Value of "this" must be of type <name>`.
pub(super) fn invalid_this(c: &mut Context<'_>, message: &str) -> RootedError {
    match c.type_error_rooted(message) {
        Ok(error) => match super::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::INVALID_THIS,
        ) {
            Ok(()) => c.throw(error),
            Err(error) => error,
        },
        Err(error) => error,
    }
}

fn invalid_this_of(c: &mut Context<'_>, name: &str) -> RootedError {
    invalid_this(c, &format!("Value of \"this\" must be of type {name}"))
}

/// The slot `slot` of the receiver, or `ERR_INVALID_THIS` naming `class`.
pub(super) fn receiver_slot(
    c: &mut Context<'_>,
    receiver: RootId,
    slot_name: &str,
    class: &str,
) -> Result<RootId, RootedError> {
    slot(c, receiver, slot_name)?.ok_or_else(|| invalid_this_of(c, class))
}

/// `ERR_MISSING_ARGS` for `names`, in Node's list form.
pub(super) fn missing_args(c: &mut Context<'_>, names: &[&str]) -> RootedError {
    let quoted = names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>();
    let list = match quoted.as_slice() {
        [one] => format!("{one} argument"),
        [first, second] => format!("{first} and {second} arguments"),
        [rest @ .., last] => format!("{}, and {last} arguments", rest.join(", ")),
        [] => String::new(),
    };
    let message = format!("The {list} must be specified");
    match c.type_error_rooted(&message) {
        Ok(error) => match super::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::MISSING_ARGS,
        ) {
            Ok(()) => c.throw(error),
            Err(error) => error,
        },
        Err(error) => error,
    }
}

/// `${value}`: ToString, a Symbol throwing.
pub(super) fn to_dom_string(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    if c.is_symbol_rooted(value)? {
        let error = c.type_error_rooted("Cannot convert a Symbol value to a string")?;
        return Err(c.throw(error));
    }
    let units = c.to_string_code_units(value)?;
    Ok(c.string_units_rooted(&units))
}
