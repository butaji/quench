//! Listener registration: `addListener` and `once`, with the once wrapper that removes itself.
use super::*;

pub(super) fn mutable_record(
    context: &mut NativeContext<'_>,
    data: RootId,
    events: RootId,
    event: RootId,
    record: RootId,
) -> Result<RootId, RootedError> {
    let key = get(context, data, "emittingKey")?;
    let emitting = context.get_property_rooted(record, key)?;
    let zero = context.number(0.0);
    if !context.greater_than_rooted(emitting, zero)? {
        return Ok(record);
    }
    let values = entries(context, record)?;
    let copy = context.array_rooted(&values)?;
    context.assign_property_rooted(copy, key, zero)?;
    let warned = get(context, record, "warned")?;
    if context.truthy_rooted(warned)? {
        let yes = context.boolean(true);
        context.assign_named_property_rooted(copy, "warned", yes)?;
    }
    context.assign_property_rooted(events, event, copy)?;
    Ok(copy)
}

pub(super) fn validate_listener(
    context: &mut NativeContext<'_>,
    listener: RootId,
) -> Result<(), RootedError> {
    if context.is_callable_rooted(listener)? {
        return Ok(());
    }
    Err(crate::modules::util_shared_vm::argument_type_error(
        context, listener, "listener", "function",
    )?)
}

/// The listener store of `target` for a registration: created when absent, otherwise the store
/// as it stands after the `newListener` notification.
fn registration_store(
    context: &mut NativeContext<'_>,
    target: RootId,
    event: RootId,
    listener: RootId,
) -> Result<RootId, RootedError> {
    let events = get(context, target, "_events")?;
    if is_undefined(context, events) {
        let store = context.null_object_rooted()?;
        context.assign_named_property_rooted(target, "_events", store)?;
        let zero = context.number(0.0);
        context.assign_named_property_rooted(target, "_eventsCount", zero)?;
        return Ok(store);
    }
    let notification = get(context, events, "newListener")?;
    if is_undefined(context, notification) {
        return Ok(events);
    }
    let payload = new_listener_payload(context, listener)?;
    let emit = get(context, target, "emit")?;
    let name = context.string_rooted("newListener");
    context.call_rooted(emit, target, &[name, event, payload])?;
    get(context, target, "_events")
}

/// The listener a `newListener` observer receives: a wrapper's original, or the listener itself
/// when it names none.
fn new_listener_payload(
    context: &mut NativeContext<'_>,
    listener: RootId,
) -> Result<RootId, RootedError> {
    let original = get(context, listener, "listener")?;
    let unnamed = context
        .rooted_value(original)
        .is_some_and(|value| value.is_null() || value.is_undefined());
    Ok(if unnamed { listener } else { original })
}

/// A second listener under an event: a fresh array holding the pair in call order.
fn pair_listeners(
    context: &mut NativeContext<'_>,
    data: RootId,
    events: RootId,
    event: RootId,
    previous: RootId,
    listener: RootId,
    prepend: bool,
) -> Result<RootId, RootedError> {
    let values = if prepend {
        [listener, previous]
    } else {
        [previous, listener]
    };
    let current = context.array_rooted(&values)?;
    let key = get(context, data, "emittingKey")?;
    let zero = context.number(0.0);
    context.assign_property_rooted(current, key, zero)?;
    context.assign_property_rooted(events, event, current)?;
    Ok(current)
}

/// An event that already holds a list gets the listener added to that list in place.
fn append_to_record(
    context: &mut NativeContext<'_>,
    data: RootId,
    events: RootId,
    event: RootId,
    record: RootId,
    listener: RootId,
    prepend: bool,
) -> Result<RootId, RootedError> {
    let current = mutable_record(context, data, events, event, record)?;
    let append = get(context, current, if prepend { "unshift" } else { "push" })?;
    context.call_rooted(append, current, &[listener])?;
    Ok(current)
}

/// Stores `listener` under `event`, returning the entry before and the entry after.
fn store_listener(
    context: &mut NativeContext<'_>,
    data: RootId,
    events: RootId,
    event: RootId,
    listener: RootId,
    prepend: bool,
) -> Result<(RootId, RootId), RootedError> {
    let previous = context.get_property_rooted(events, event)?;
    let current = if is_undefined(context, previous) {
        context.assign_property_rooted(events, event, listener)?;
        listener
    } else if context.is_callable_rooted(previous)? {
        pair_listeners(context, data, events, event, previous, listener, prepend)?
    } else {
        append_to_record(context, data, events, event, previous, listener, prepend)?
    };
    Ok((previous, current))
}

/// Registration mutates an idle listener array and copies only an active array.
pub(crate) fn add_listener(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let target = args.first().copied().unwrap_or(missing);
    let event = args.get(1).copied().unwrap_or(missing);
    let listener = args.get(THIRD_ARGUMENT).copied().unwrap_or(missing);
    let prepend = args.get(FOURTH_ARGUMENT).copied().unwrap_or(missing);
    let prepend = context.truthy_rooted(prepend)?;
    validate_listener(context, listener)?;
    let data = context.host_function_data()?;
    let events = registration_store(context, target, event, listener)?;
    let (previous, current) = store_listener(context, data, events, event, listener, prepend)?;
    crate::modules::event_limits_shared_vm::registered(
        context, data, target, event, previous, current,
    )?;
    Ok(target)
}

/// Once's fired bit is private to its wrapper and changes before public removal.
pub(crate) fn once_invoke(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = context.host_function_data()?;
    let fired = get(context, state, "fired")?;
    if context.truthy_rooted(fired)? {
        return Ok(context.undefined());
    }
    let yes = context.boolean(true);
    context.assign_named_property_rooted(state, "fired", yes)?;
    let target = get(context, state, "target")?;
    let event = get(context, state, "type")?;
    let listener = get(context, state, "listener")?;
    let wrapper = get(context, state, "wrapper")?;
    let remove = get(context, target, "removeListener")?;
    context.call_rooted(remove, target, &[event, wrapper])?;
    context.call_rooted(listener, target, args)
}

pub(crate) fn once(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let target = args.first().copied().unwrap_or(missing);
    let event = args.get(1).copied().unwrap_or(missing);
    let listener = args.get(THIRD_ARGUMENT).copied().unwrap_or(missing);
    let prepend = args.get(FOURTH_ARGUMENT).copied().unwrap_or(missing);
    let prepend = context.truthy_rooted(prepend)?;
    validate_listener(context, listener)?;
    let data = context.host_function_data()?;
    let no = context.boolean(false);
    let state = context.null_object_rooted()?;
    for (name, value) in [
        ("api", data),
        ("target", target),
        ("type", event),
        ("listener", listener),
        ("fired", no),
    ] {
        context.assign_named_property_rooted(state, name, value)?;
    }
    // Named as Node's bound wrapper reads.
    let wrapper = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("emitterOnceInvoke"),
        "bound onceWrapper",
        state,
    )?;
    context.assign_named_property_rooted(state, "wrapper", wrapper)?;
    context.assign_named_property_rooted(wrapper, "listener", listener)?;
    let add = get(
        context,
        target,
        if prepend { "prependListener" } else { "on" },
    )?;
    context.call_rooted(add, target, &[event, wrapper])?;
    Ok(target)
}
