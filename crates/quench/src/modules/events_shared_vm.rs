//! The `events` module: the shared EventEmitter class with Node's static helpers, and the
//! event group's shared data (`SharedNodeState::event_targets_api`) that builds the DOM event
//! family on first use.

use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, FunctionName, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::{Context, THIRD_ARGUMENT, arg, get, node_state, set_checked};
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

pub(crate) fn module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let module = get(context, global, "__nodeEventEmitter")?;
    set_checked(context, module, "EventEmitter", module, "install shared events property ")?;
    for (property, name, operation, length) in STATICS {
        let function = context.host_function_named(operation.id(), name)?;
        let length_member = Member::Data(Key::Name("length"), DataValue::Number(length));
        install_members(context, function, &[length_member], Attrs::CONFIGURABLE, &[])?;
        set_checked(context, module, property, function, "install shared events property ")?;
    }
    let data = super::event_target_shared_vm::api(context)?;
    super::emitter_async_resource_shared_vm::install(context, module)?;
    let monitor = get(context, data, "monitorKey")?;
    set_checked(context, module, "errorMonitor", monitor, "install shared events property ")?;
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
    set_checked(context, data, "rejectionKey", rejection_key, "install shared events property ")?;
    let maximum = context.number(super::event_limits_shared_vm::DEFAULT_MAX_LISTENERS);
    set_checked(context, data, "defaultMaxListeners", maximum, "install shared events property ")?;
    set_checked(context, data, "maxKey", max_key, "install shared events property ")?;
    set_checked(context, data, "warnedKey", warned_key, "install shared events property ")?;
    install_strict_operations(context, global, data)?;
    let resist_key = fresh_symbol(context, symbol, "kResistStopPropagation")?;
    set_checked(context, data, "resistKey", resist_key, "install shared events property ")?;
    install_abort_listener_options(context, global, data, resist_key)?;
    let dispose_symbol = get(context, symbol, "dispose")?;
    set_checked(context, data, "disposeKey", dispose_symbol, "install shared events property ")?;
    let dispose_factory =
        context.host_function(crate::host::shared_vm::operation!("disposableFactory"))?;
    set_checked(context, data, "disposeFactory", dispose_factory, "install shared events property ")?;
    set_checked(context, data, "brandKey", brand_key, "install shared events property ")?;
    let retained = context.retain(data)?;
    node_state(context).borrow_mut().apis.event_targets_api = Some(retained);
    // The DOM event family is built on first use.
    let initialize =
        context.host_function(crate::host::shared_vm::operation!("eventGlobalsInitialize"))?;
    context.define_lazy_data_properties_rooted(global, EVENT_GLOBALS, false, initialize)?;
    let messaging = context.host_function(crate::host::shared_vm::operation!(
        "messagingGlobalsInitialize"
    ))?;
    context.define_lazy_data_properties_rooted(global, MESSAGING_GLOBALS, false, messaging)?;
    Ok(())
}

/// `Symbol.for(description)`: the registry's symbol for `description`.
fn registered_symbol(
    context: &mut Context<'_>,
    registry: RootId,
    symbol: RootId,
    description: &str,
) -> Result<RootId, RootedError> {
    let description = context.string_rooted(description);
    context.call_rooted(registry, symbol, &[description])
}

/// `Symbol(description)`: a fresh symbol.
fn fresh_symbol(
    context: &mut Context<'_>,
    symbol: RootId,
    description: &str,
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let description = context.string_rooted(description);
    context.call_rooted(symbol, undefined, &[description])
}

/// The data object's symbol keys: the public event symbols, then the private slot symbols.
fn install_symbol_fields(context: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    for (field, description) in [
        ("captureKey", "kCapture"),
        ("shapeKey", "shapeMode"),
        ("emittingKey", "events.emitting"),
        ("monitorKey", "events.errorMonitor"),
    ] {
        let key = context.symbol_rooted(Some(description));
        set_checked(context, data, field, key, "install shared events property ")?;
    }
    for field in [
        super::event_target_shared_vm::EVENT_SLOT,
        super::event_target_shared_vm::TARGET_SLOT,
        super::event_target_shared_vm::DETAIL_SLOT,
        super::event_target_shared_vm::LISTENER_HOOK_SLOT,
        super::abort_controller_shared_vm::SIGNAL_SLOT,
        super::abort_controller_shared_vm::CONTROLLER_SLOT,
        super::dom_exception_shared_vm::SLOT,
        super::emitter_async_resource_shared_vm::RESOURCE_SLOT,
        super::emitter_async_resource_shared_vm::EMITTER_SLOT,
    ] {
        let key = context.private_symbol_rooted(Some(field));
        set_checked(context, data, field, key, "install shared events property ")?;
    }
    Ok(())
}

/// The data object's strict `assign` and `delete` operations and the `String` constructor.
fn install_strict_operations(
    context: &mut Context<'_>,
    global: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let assign = context
        .host_function_named(crate::host::shared_vm::operation!("strictAssign"), "assign")?;
    set_checked(context, data, "assign", assign, "install shared events property ")?;
    let delete = context
        .host_function_named(crate::host::shared_vm::operation!("strictDelete"), "delete")?;
    set_checked(context, data, "delete", delete, "install shared events property ")?;
    let string = get(context, global, "String")?;
    set_checked(context, data, "stringCtor", string, "install shared events property ")
}

/// The frozen `{ once: true, [resist_key]: true }` options of abort listeners.
fn install_abort_listener_options(
    context: &mut Context<'_>,
    global: RootId,
    data: RootId,
    resist_key: RootId,
) -> Result<(), RootedError> {
    let options = context.null_object_rooted()?;
    let yes = context.boolean(true);
    set_checked(context, options, "once", yes, "install shared events property ")?;
    let resist = Member::Data(Key::Rooted(resist_key), DataValue::Capture(0));
    install_members(context, options, &[resist], Attrs::ENUMERABLE, &[yes])?;
    let object = get(context, global, "Object")?;
    let freeze = get(context, object, "freeze")?;
    context.call_rooted(freeze, object, &[options])?;
    set_checked(context, data, "abortListenerOptions", options, "install shared events property ")
}

/// The globals the messaging installer defines, in definition order.
pub(crate) const MESSAGING_GLOBALS: &[&str] =
    &["MessagePort", "MessageChannel", "BroadcastChannel"];
/// The DOM event family's globals, in definition order, with the data member holding each.
const EVENT_CLASSES: [(&str, &str); 6] = [
    ("DOMException", "domExceptionCtor"),
    ("AbortSignal", "abortSignalCtor"),
    ("AbortController", "abortControllerCtor"),
    ("Event", "eventCtor"),
    ("EventTarget", "eventTargetCtor"),
    ("CustomEvent", "customEventCtor"),
];
pub(crate) const EVENT_GLOBALS: &[&str] = &{
    let mut names = [""; EVENT_CLASSES.len()];
    let mut index = 0;
    while index < names.len() {
        names[index] = EVENT_CLASSES[index].0;
        index += 1;
    }
    names
};

/// The DOM event family, built once into the event group's data.
pub(crate) fn event_family(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let data = super::event_target_shared_vm::api(context)?;
    let built = get(context, data, "eventTargetCtor")?;
    if !context.is_callable_rooted(built)? {
        super::dom_exception_shared_vm::class(context)?;
        super::event_target_shared_vm::install(context, data)?;
        super::abort_controller_shared_vm::install(context, data)?;
    }
    Ok(data)
}

/// The lazy globals' initializer: defines the DOM event family's classes.
pub(crate) fn initialize_event_globals(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = event_family(context)?;
    let global = context.global_root()?;
    let mut members = Vec::with_capacity(EVENT_CLASSES.len());
    let mut classes = Vec::with_capacity(EVENT_CLASSES.len());
    for (name, member) in EVENT_CLASSES {
        classes.push(get(context, data, member)?);
        members.push(Member::Data(Key::Name(name), DataValue::Capture(classes.len() - 1)));
    }
    install_members(context, global, &members, Attrs::HIDDEN, &classes)?;
    Ok(context.undefined())
}

/// `events.listenerCount(emitter, type)`: the emitter's own `listenerCount`, else
/// `EventEmitter.prototype.listenerCount` on it.
pub(crate) fn listener_count(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let emitter = arg(context, args, 0);
    let event = arg(context, args, 1);
    let method = get(context, emitter, "listenerCount")?;
    if context.is_callable_rooted(method)? {
        return context.call_rooted(method, emitter, &[event]);
    }
    let global = context.global_root()?;
    let class = get(context, global, "__nodeEventEmitter")?;
    let prototype = get(context, class, "prototype")?;
    let count = get(context, prototype, "listenerCount")?;
    context.call_rooted(count, emitter, &[event])
}

fn invalid_emitter(context: &mut Context<'_>, emitter: RootId, expected: &str) -> RootedError {
    match super::util_shared_vm::argument_type_error(context, emitter, "emitter", expected) {
        Ok(error) | Err(error) => error,
    }
}

/// `getEventListeners(emitterOrTarget, type)`: a copy of the listeners in order.
pub(crate) fn get_event_listeners(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let emitter = arg(context, args, 0);
    let event = arg(context, args, 1);
    let method = if super::event_target_shared_vm::is_object_like(context, emitter)? {
        get(context, emitter, "listeners")?
    } else {
        context.undefined()
    };
    if context.is_callable_rooted(method)? {
        return context.call_rooted(method, emitter, &[event]);
    }
    event_family(context)?;
    if !super::event_target_shared_vm::is_event_target(context, emitter)? {
        return Err(invalid_emitter(
            context,
            emitter,
            "EventEmitter or EventTarget",
        ));
    }
    // Node keys its listener map by the type as given.
    if context.string_text(event)?.is_none() {
        return context.array_rooted(&[]);
    }
    let listeners = super::event_target_shared_vm::listeners(context, emitter, event)?;
    context.array_rooted(&listeners)
}

/// `addAbortListener(signal, listener)`: `listener` runs once on abort, or in a microtask
/// when the signal already aborted; the result's `[Symbol.dispose]()` unregisters it.
pub(crate) fn add_abort_listener(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let signal = arg(context, args, 0);
    let listener = arg(context, args, 1);
    validate_abort_listener_arguments(context, signal, listener)?;
    let registration = register_abort_listener(context, signal, listener)?;
    let dispose = context.host_function_with_data(
        crate::host::shared_vm::operation!("abortListenerDispose"),
        registration,
    )?;
    let data = super::event_target_shared_vm::api(context)?;
    let key = get(context, data, "disposeKey")?;
    let undefined = context.undefined();
    disposable_factory(context, undefined, &[dispose, key])
}

/// Throws unless `signal` is an AbortSignal and `listener` is callable.
fn validate_abort_listener_arguments(
    context: &mut Context<'_>,
    signal: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    if context
        .rooted_value(signal)
        .is_some_and(|value| value.is_undefined())
    {
        return Err(super::util_shared_vm::argument_type_error(
            context,
            signal,
            "signal",
            "AbortSignal",
        )?);
    }
    super::util_shared_vm::validate_abort_signal(context, signal, "signal")?;
    if !context.is_callable_rooted(listener)? {
        return Err(super::util_shared_vm::argument_type_error(
            context, listener, "listener", "function",
        )?);
    }
    Ok(())
}

/// Adds `listener` to `signal`, or queues it as a microtask when the signal already aborted.
/// Returns the live registration `[signal, listener]`, or `[]` for the microtask case.
fn register_abort_listener(
    context: &mut Context<'_>,
    signal: RootId,
    listener: RootId,
) -> Result<RootId, RootedError> {
    if super::abort_controller_shared_vm::aborted(context, signal)? {
        let job = context.host_function_with_data(
            crate::host::shared_vm::operation!("abortedListenerJob"),
            listener,
        )?;
        context.queue_microtask_rooted(job, &[])?;
        return context.array_rooted(&[]);
    }
    let data = super::event_target_shared_vm::api(context)?;
    let options = get(context, data, "abortListenerOptions")?;
    let add = get(context, signal, "addEventListener")?;
    let event = context.string_rooted("abort");
    context.call_rooted(add, signal, &[event, listener, options])?;
    context.array_rooted(&[signal, listener])
}

/// The microtask that calls a listener added to an already aborted signal.
pub(crate) fn aborted_listener_job(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let listener = context.host_function_data()?;
    let undefined = context.undefined();
    context.call_rooted(listener, undefined, &[])?;
    Ok(undefined)
}

/// The disposable's operation: removes a live registration (`[signal, listener]`).
pub(crate) fn abort_listener_dispose(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let registration = context.host_function_data()?;
    let parts = context.array_like_values_rooted(registration)?;
    if let [signal, listener] = parts[..] {
        let remove = get(context, signal, "removeEventListener")?;
        let event = context.string_rooted("abort");
        context.call_rooted(remove, signal, &[event, listener])?;
    }
    Ok(context.undefined())
}

/// `(object, key, value) => { 'use strict'; object[key] = value; }`: an assignment that
/// throws where `[[Set]]` refuses it.
pub(crate) fn strict_assign(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (object, key, value) = (
        arg(context, args, 0),
        arg(context, args, 1),
        arg(context, args, THIRD_ARGUMENT),
    );
    if !context.set_property_rooted(object, key, value, object)? {
        let name = context.to_string(key)?;
        let error = context.type_error_rooted(&format!(
            "Cannot assign to read only property '{name}' of object"
        ))?;
        return Err(context.throw(error));
    }
    Ok(context.undefined())
}

/// `(object, key) => { 'use strict'; delete object[key]; }`: a deletion that throws where
/// `[[Delete]]` refuses it.
pub(crate) fn strict_delete(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (object, key) = (arg(context, args, 0), arg(context, args, 1));
    if !context.delete_property_rooted(object, key)? {
        let name = context.to_string(key)?;
        let error =
            context.type_error_rooted(&format!("Cannot delete property '{name}' of object"))?;
        return Err(context.throw(error));
    }
    Ok(context.undefined())
}

/// `(dispose, key) => ({ __proto__: null, [key]() { dispose(); } })`: the disposable an
/// abort listener registration returns.
pub(crate) fn disposable_factory(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (dispose, key) = (arg(context, args, 0), arg(context, args, 1));
    let disposable = context.null_object_rooted()?;
    let method = Member::Method(
        Method::keyed(
            Key::Rooted(key),
            crate::host::shared_vm::marked_operation!("disposableDispose"),
            MethodData::Capture(0),
        )
        .with_function_name(FunctionName::Exact("[Symbol.dispose]")),
    );
    install_members(context, disposable, &[method], Attrs::ENUMERABLE, &[dispose])?;
    Ok(disposable)
}

/// The disposable's method: calls its `dispose`.
pub(crate) fn disposable_dispose(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let dispose = context.host_function_data()?;
    let undefined = context.undefined();
    context.call_rooted(dispose, undefined, &[])?;
    Ok(context.undefined())
}
