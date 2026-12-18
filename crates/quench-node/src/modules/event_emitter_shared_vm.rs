//! EventEmitter inspection derives copies and counts from its listener store.

use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::{FOURTH_ARGUMENT, THIRD_ARGUMENT, arg, get, is_undefined, node_state};
use quench_runtime::{NativeContext, RootId, RootedError};
use crate::host::shared_vm::operation;

#[path = "event_emitter_shared_vm/dispatch.rs"]
mod dispatch;
#[path = "event_emitter_shared_vm/mutation.rs"]
mod mutation;
#[path = "event_emitter_shared_vm/prototype.rs"]
mod prototype;
#[path = "event_emitter_shared_vm/removal.rs"]
mod removal;

pub(crate) use dispatch::emit;
pub(crate) use mutation::{add_listener, once, once_invoke};
use prototype::PROTOTYPE_METHODS;
pub(crate) use prototype::{
    proto_add_listener, proto_emit, proto_event_names, proto_listener_count, proto_listeners,
    proto_once, proto_prepend_listener, proto_prepend_once_listener, proto_raw_listeners,
    proto_remove_all_listeners, proto_remove_listener,
};
pub(crate) use removal::{remove_all_listeners, remove_listener};

fn arguments(context: &mut NativeContext<'_>, args: &[RootId]) -> (RootId, RootId) {
    let undefined = context.undefined();
    (
        args.first().copied().unwrap_or(undefined),
        args.get(1).copied().unwrap_or(undefined),
    )
}
fn record(
    context: &mut NativeContext<'_>,
    emitter: RootId,
    event: RootId,
) -> Result<RootId, RootedError> {
    let events = get(context, emitter, "_events")?;
    if is_undefined(context, events) {
        return Ok(events);
    }
    context.get_property_rooted(events, event)
}
fn entries(context: &mut NativeContext<'_>, record: RootId) -> Result<Vec<RootId>, RootedError> {
    if is_undefined(context, record) {
        return Ok(Vec::new());
    }
    if context.is_callable_rooted(record)? {
        return Ok(vec![record]);
    }
    let length = get(context, record, "length")?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or_default()
        .max(0.0) as usize;
    (0..length)
        .map(|index| {
            let key = context.number(index as f64);
            context.get_property_rooted(record, key)
        })
        .collect()
}

/// Defines the prototype's methods, their aliases `on` and `off` (of `addListener` and
/// `removeListener`), and the limit methods, in key order.
fn install_prototype(
    context: &mut NativeContext<'_>,
    prototype: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let mut members: Vec<Member> = PROTOTYPE_METHODS
        .iter()
        .map(|&(name, operation, _)| {
            Member::Method(Method::named(name, operation, MethodData::Capture(0)))
        })
        .collect();
    let position = |name: &str| {
        PROTOTYPE_METHODS
            .iter()
            .position(|&(method, _, _)| method == name)
            .ok_or_else(|| RootedError::host("emitter prototype method missing"))
    };
    members.push(Member::Alias(Key::Name("on"), position("addListener")?, Attrs::ENUMERABLE));
    members.push(Member::Alias(
        Key::Name("off"),
        position("removeListener")?,
        Attrs::ENUMERABLE,
    ));
    install_members(context, prototype, &members, Attrs::ENUMERABLE, &[data])?;
    super::event_limits_shared_vm::define_prototype_max_listeners(context, data, prototype)
}

/// Defines the prototype's methods eagerly, and the constructor's statics as one lazy group
/// whose initializer is `initialize_statics`.
pub(crate) fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let emitter = get(context, global, "__nodeEventEmitter")?;
    let prototype = get(context, emitter, "prototype")?;
    let data = node_state(context)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("emitter configuration missing"))?;
    install_prototype(context, prototype, data)?;
    let initializer = context.host_function_with_data(operation!("emitterStaticsInitialize"), data)?;
    define_lazy_group(context, emitter, STATIC_NAMES, initializer)?;
    context.release_root(initializer);
    Ok(())
}

/// The static members of the emitter constructor, in key order, with whether each is enumerable
/// while pending.
const STATIC_NAMES: &[(&str, bool)] = &[
    ("init", true),
    ("captureRejectionSymbol", true),
    ("usingDomains", true),
    ("captureRejections", true),
    ("getMaxListeners", true),
    ("setMaxListeners", true),
    ("defaultMaxListeners", true),
    ("kMaxEventTargetListeners", false),
    ("kMaxEventTargetListenersWarned", false),
];

/// Defines `names` on `holder` as one lazy group whose `initializer` defines them all.
fn define_lazy_group(
    context: &mut NativeContext<'_>,
    holder: RootId,
    names: &[(&str, bool)],
    initializer: RootId,
) -> Result<(), RootedError> {
    let members: Vec<(RootId, bool, bool)> = names
        .iter()
        .map(|&(name, enumerable)| (context.string_rooted(name), enumerable, true))
        .collect();
    context.define_lazy_members_rooted(holder, &members, initializer)
}

/// The lazy statics group's initializer: `init`, the capture symbol, the domains flag, and the
/// limit members of the emitter constructor.
pub(crate) fn initialize_statics(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let emitter = arg(context, args, 0);
    let data = context.host_function_data()?;
    define_statics(context, data, emitter)?;
    super::event_constructor_shared_vm::define_capture_rejections(context, data, emitter)?;
    super::event_limits_shared_vm::define_emitter_limits(context, data, emitter)?;
    Ok(context.undefined())
}

pub(crate) fn names(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (emitter, _) = arguments(context, args);
    let count = get(context, emitter, "_eventsCount")?;
    let zero = context.number(0.0);
    if context.strict_equal_rooted(count, zero)? {
        return context.array_rooted(&[]);
    }
    let events = get(context, emitter, "_events")?;
    let mut names = Vec::new();
    for key in context.own_keys_rooted(events)? {
        let value = context.get_property_rooted(events, key)?;
        if !is_undefined(context, value) {
            names.push(key);
        }
    }
    context.array_rooted(&names)
}

pub(crate) fn raw_listeners(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (emitter, event) = arguments(context, args);
    let record = record(context, emitter, event)?;
    let entries = entries(context, record)?;
    context.array_rooted(&entries)
}

pub(crate) fn listeners(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (emitter, event) = arguments(context, args);
    let record = record(context, emitter, event)?;
    let mut entries = entries(context, record)?;
    for listener in &mut entries {
        let original = get(context, *listener, "listener")?;
        if context.truthy_rooted(original)? {
            *listener = original;
        }
    }
    context.array_rooted(&entries)
}

pub(crate) fn count(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (emitter, event) = arguments(context, args);
    let record = record(context, emitter, event)?;
    if is_undefined(context, record) {
        return Ok(context.number(0.0));
    }
    let undefined = context.undefined();
    let listener = args.get(THIRD_ARGUMENT).copied().unwrap_or(undefined);
    let filtered = !context
        .rooted_value(listener)
        .is_some_and(|value| value.is_null() || value.is_undefined());
    if !filtered {
        return if context.is_callable_rooted(record)? {
            Ok(context.number(1.0))
        } else {
            get(context, record, "length")
        };
    }
    let mut count = 0;
    for entry in entries(context, record)? {
        if context.strict_equal_rooted(entry, listener)? {
            count += 1;
            continue;
        }
        let original = get(context, entry, "listener")?;
        if context.strict_equal_rooted(original, listener)? {
            count += 1;
        }
    }
    Ok(context.number(count as f64))
}

/// The retained string `"error"` (`SharedNodeState::error_event_name`).
fn error_event_name(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    if let Some(name) = shared.borrow().apis.error_event_name {
        return Ok(name);
    }
    let name = context.string_rooted("error");
    let name = context.retain(name)?;
    shared.borrow_mut().apis.error_event_name = Some(name);
    Ok(name)
}

/// Calls the listeners of `event` with `arguments`: `record` is one function or the array of
/// them. The emitting counter belongs to the listener array, including nested emits.
pub(crate) fn emit_listeners(
    context: &mut NativeContext<'_>,
    target: RootId,
    event: RootId,
    arguments: &[RootId],
    record: RootId,
) -> Result<RootId, RootedError> {
    if is_undefined(context, record) {
        return Ok(context.boolean(false));
    }
    let data = context.host_function_data()?;
    if context.is_callable_rooted(record)? {
        let result = context.call_rooted(record, target, arguments)?;
        super::event_constructor_shared_vm::capture_result(
            context, data, target, result, event, arguments,
        )?;
        return Ok(context.boolean(true));
    }
    let key = get(context, data, "emittingKey")?;
    let count = context.get_property_rooted(record, key)?;
    let next = context.numeric_update_rooted(count, false)?;
    context.assign_property_rooted(record, key, next)?;
    let result = call_each_listener(context, data, target, event, arguments, record);
    // Like a JS finally block, a failing counter restoration supersedes the call.
    let cleanup = release_emitting(context, record, key);
    if let Err(cleanup) = cleanup {
        if let Err(error) = result {
            if let Some(exception) = error.exception {
                context.release_root(exception);
            }
        }
        return Err(cleanup);
    }
    result?;
    Ok(context.boolean(true))
}

/// Calls each listener of the array in order, as its length is read on every step.
fn call_each_listener(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    event: RootId,
    arguments: &[RootId],
    record: RootId,
) -> Result<(), RootedError> {
    let mut index = 0;
    loop {
        let length = get(context, record, "length")?;
        let position = context.number(index as f64);
        if !context.greater_than_rooted(length, position)? {
            break;
        }
        let listener = context.get_property_rooted(record, position)?;
        let result = context.call_rooted(listener, target, arguments)?;
        super::event_constructor_shared_vm::capture_result(
            context, data, target, result, event, arguments,
        )?;
        index += 1;
    }
    Ok(())
}

/// Decrements the listener array's emitting counter once an emit finishes.
fn release_emitting(
    context: &mut NativeContext<'_>,
    record: RootId,
    key: RootId,
) -> Result<(), RootedError> {
    let count = context.get_property_rooted(record, key)?;
    let next = context.numeric_update_rooted(count, true)?;
    context.assign_property_rooted(record, key, next)
}

/// The registry symbol a stream stores its owning stream under.
const STREAM_OWNER: &str = "quench.internal.streamOwner";
/// `EventEmitter.captureRejectionSymbol`.
const REJECTION_SYMBOL: &str = "nodejs.rejection";

fn symbol_for(context: &mut NativeContext<'_>, description: &str) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let symbol = get(context, global, "Symbol")?;
    let registry = get(context, symbol, "for")?;
    let description = context.string_rooted(description);
    context.call_rooted(registry, symbol, &[description])
}

/// `EventEmitter` (callable as `EventEmitter.call(this)` and with `new`): runs
/// `EventEmitter.init` on the receiver, whatever function that property holds (`node:domain`
/// replaces it).
pub(crate) fn constructor(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let emitter = get(c, data, "emitter")?;
    let init = get(c, emitter, "init")?;
    c.call_rooted(init, this, args)?;
    Ok(c.undefined())
}

/// The `_events` the receiver's prototype holds, or `undefined` when it has no object prototype.
fn inherited_events(c: &mut NativeContext<'_>, this: RootId) -> Result<RootId, RootedError> {
    let prototype = c.prototype_rooted(this)?;
    if c.is_object_rooted(prototype)? {
        get(c, prototype, "_events")
    } else {
        Ok(c.undefined())
    }
}

/// Gives the receiver a fresh listener store when it has none of its own (its `_events` is
/// absent or the prototype's); returns whether the store is fresh.
fn claim_store(c: &mut NativeContext<'_>, this: RootId) -> Result<bool, RootedError> {
    let events = get(c, this, "_events")?;
    let inherited = inherited_events(c, this)?;
    let fresh = is_undefined(c, events) || c.strict_equal_rooted(events, inherited)?;
    if fresh {
        let store = c.null_object_rooted()?;
        c.assign_named_property_rooted(this, quench_runtime::static_name!("_events"), store)?;
        let zero = c.number(0.0);
        c.assign_named_property_rooted(this, quench_runtime::static_name!("_eventsCount"), zero)?;
    }
    Ok(fresh)
}

/// Keeps the receiver's own `_maxListeners`, leaving it `undefined` when it has none.
fn keep_max_listeners(c: &mut NativeContext<'_>, this: RootId) -> Result<(), RootedError> {
    let maximum = get(c, this, "_maxListeners")?;
    if !c.truthy_rooted(maximum)? {
        let missing = c.undefined();
        c.assign_named_property_rooted(this, quench_runtime::static_name!("_maxListeners"), missing)?;
    }
    Ok(())
}

/// The stored `captureRejections` flag: `true` when the option is truthy (validated first),
/// otherwise the shared default.
fn capture_rejections_value(
    c: &mut NativeContext<'_>,
    data: RootId,
    capture_key: RootId,
    capture: RootId,
) -> Result<RootId, RootedError> {
    if c.truthy_rooted(capture)? {
        let missing = c.undefined();
        super::event_constructor_shared_vm::validate_capture_rejections(c, missing, &[capture])?;
        return Ok(c.boolean(true));
    }
    let emitter = get(c, data, "emitter")?;
    let shared = get(c, emitter, "prototype")?;
    c.get_property_rooted(shared, capture_key)
}

/// Reads the `captureRejections` option of `init`'s first argument into the receiver.
fn set_capture_rejections(
    c: &mut NativeContext<'_>,
    data: RootId,
    this: RootId,
    capture_key: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let options = arg(c, args, 0);
    let capture = if c.is_object_rooted(options)? {
        get(c, options, "captureRejections")?
    } else {
        c.undefined()
    };
    let value = capture_rejections_value(c, data, capture_key, capture)?;
    c.set_property_rooted(this, capture_key, value, this)?;
    Ok(())
}

/// `EventEmitter.init(options)`: a fresh listener store unless the receiver inherits one it
/// already shadows, `_maxListeners` kept or `undefined`, and the capture-rejections flag.
pub(crate) fn init(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let shape_key = get(c, data, "shapeKey")?;
    let capture_key = get(c, data, "captureKey")?;
    let fresh = claim_store(c, this)?;
    let shaped = c.boolean(!fresh);
    c.set_property_rooted(this, shape_key, shaped, this)?;
    keep_max_listeners(c, this)?;
    set_capture_rejections(c, data, this, capture_key, args)?;
    Ok(c.undefined())
}

/// The statics `init`, `captureRejectionSymbol` and `usingDomains`, which the statics group
/// defines on the first read of any of the emitter's statics.
fn define_statics(
    c: &mut NativeContext<'_>,
    data: RootId,
    emitter: RootId,
) -> Result<(), RootedError> {
    // Node assigns `init` an anonymous function.
    let init = c.host_function_named_with_data(operation!("emitterInit"), "", data)?;
    c.assign_named_property_rooted(emitter, quench_runtime::static_name!("init"), init)?;
    let rejection = symbol_for(c, REJECTION_SYMBOL)?;
    c.assign_named_property_rooted(emitter, quench_runtime::static_name!("captureRejectionSymbol"), rejection)?;
    let no = c.boolean(false);
    c.assign_named_property_rooted(emitter, quench_runtime::static_name!("usingDomains"), no)
}

/// Defines the shared `EventEmitter` class as `globalThis.__nodeEventEmitter`.
pub(crate) fn install_class(
    c: &mut NativeContext<'_>,
    data: RootId,
) -> Result<RootId, RootedError> {
    let emitter = c.host_constructor_named_with_data(
        operation!("emitterConstructor"),
        "EventEmitter",
        data,
    )?;
    c.assign_named_property_rooted(data, quench_runtime::static_name!("emitter"), emitter)?;
    let global = c.global_root()?;
    let global_member = Member::Data(Key::Name("__nodeEventEmitter"), DataValue::Capture(0));
    install_members(c, global, &[global_member], Attrs::CONFIGURABLE, &[emitter])?;
    Ok(emitter)
}
