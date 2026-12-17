//! The `events` module: the shared EventEmitter class with Node's static helpers, and the
//! event group's shared data (`SharedNodeState::event_targets_api`) that builds the DOM event
//! family on first use.

mod classes;
mod data;
mod disposable;
mod listeners;
mod strict;

pub(crate) use classes::{event_family, initialize_event_globals};
pub use classes::{EVENT_GLOBALS, MESSAGING_GLOBALS};
pub(crate) use disposable::{disposable_dispose, disposable_factory};
pub(crate) use listeners::{
    abort_listener_dispose, aborted_listener_job, add_abort_listener, get_event_listeners,
    listener_count,
};
pub(crate) use strict::{strict_assign, strict_delete};

use crate::host::shared_vm::{marked_operation, operation, MarkedOperation};
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{get, node_state, set_checked, Context};
use data::{
    fresh_symbol, install_abort_listener_options, install_dispose_fields,
    install_strict_operations, install_symbol_fields, registered_symbol,
};
use quench_runtime::{RootId, RootedError};

/// The `events` module's static functions: (property, function name, operation, length).
/// Node assigns `listenerCount` an anonymous function.
const STATICS: [(&str, &str, MarkedOperation, f64); 5] = [
    ("once", "once", marked_operation!("eventsOnce"), 2.0),
    ("on", "on", marked_operation!("eventsOn"), 2.0),
    (
        "getEventListeners",
        "getEventListeners",
        marked_operation!("eventsGetEventListeners"),
        2.0,
    ),
    (
        "addAbortListener",
        "addAbortListener",
        marked_operation!("eventsAddAbortListener"),
        2.0,
    ),
    (
        "listenerCount",
        "",
        marked_operation!("eventsListenerCount"),
        2.0,
    ),
];

/// Sets `name` on the object `object` as the `events` module installs its members.
fn set_field(
    context: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    set_checked(
        context,
        object,
        name,
        value,
        "install shared events property ",
    )
}

pub(crate) fn module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let module = get(context, global, "__nodeEventEmitter")?;
    set_field(context, module, "EventEmitter", module)?;
    for (property, name, operation, length) in STATICS {
        let function = context.host_function_named(operation.id(), name)?;
        let length_member = Member::Data(Key::Name("length"), DataValue::Number(length));
        install_members(
            context,
            function,
            &[length_member],
            Attrs::CONFIGURABLE,
            &[],
        )?;
        set_field(context, module, property, function)?;
    }
    let data = crate::modules::event_target_shared_vm::api(context)?;
    crate::modules::emitter_async_resource_shared_vm::install(context, module)?;
    let monitor = get(context, data, "monitorKey")?;
    set_field(context, module, "errorMonitor", monitor)?;
    Ok(module)
}

pub(crate) fn initialize_targets(context: &mut Context<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let symbol = get(context, global, "Symbol")?;
    let registry = get(context, symbol, "for")?;
    let brand_key = registered_symbol(context, registry, symbol, "nodejs.event_target")?;
    let max_key = fresh_symbol(context, symbol, "events.maxEventTargetListeners")?;
    let warned_key = fresh_symbol(context, symbol, "events.maxEventTargetListenersWarned")?;
    let data = context.null_object_rooted()?;
    install_symbol_fields(context, data)?;
    let rejection_key = registered_symbol(context, registry, symbol, "nodejs.rejection")?;
    set_field(context, data, "rejectionKey", rejection_key)?;
    let maximum = context.number(crate::modules::event_limits_shared_vm::DEFAULT_MAX_LISTENERS);
    set_field(context, data, "defaultMaxListeners", maximum)?;
    set_field(context, data, "maxKey", max_key)?;
    set_field(context, data, "warnedKey", warned_key)?;
    install_strict_operations(context, global, data)?;
    let resist_key = fresh_symbol(context, symbol, "kResistStopPropagation")?;
    set_field(context, data, "resistKey", resist_key)?;
    install_abort_listener_options(context, global, data, resist_key)?;
    install_dispose_fields(context, symbol, data)?;
    set_field(context, data, "brandKey", brand_key)?;
    publish_targets(context, global, data)
}

/// Publishes the data object as the event group's API, and defines the lazy globals that build
/// the event family and the messaging classes on first use.
fn publish_targets(
    context: &mut Context<'_>,
    global: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let retained = context.retain(data)?;
    node_state(context).borrow_mut().apis.event_targets_api = Some(retained);
    // The DOM event family is built on first use.
    let initialize = context.host_function(operation!("eventGlobalsInitialize"))?;
    context.define_lazy_data_properties_rooted(global, EVENT_GLOBALS, false, initialize)?;
    let messaging = context.host_function(operation!("messagingGlobalsInitialize"))?;
    context.define_lazy_data_properties_rooted(global, MESSAGING_GLOBALS, false, messaging)?;
    Ok(())
}
