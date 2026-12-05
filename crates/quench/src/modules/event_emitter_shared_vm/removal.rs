//! Listener removal: `removeListener` and `removeAllListeners`, with their notifications and the
//! reset of a store left without listeners.
use super::mutation::{mutable_record, validate_listener};
use super::*;
use crate::modules::event_constructor_shared_vm::event_removed;

enum RemovedListener {
    Record { record: RootId, requested: RootId },
    Argument(RootId),
}

fn notify_removed(
    context: &mut NativeContext<'_>,
    target: RootId,
    events: RootId,
    event: RootId,
    listener: RemovedListener,
) -> Result<(), RootedError> {
    let notification = get(context, events, "removeListener")?;
    if !is_undefined(context, notification) {
        let listener = match listener {
            RemovedListener::Record { record, requested } => {
                let original = get(context, record, "listener")?;
                if context.truthy_rooted(original)? {
                    original
                } else {
                    requested
                }
            }
            RemovedListener::Argument(listener) => listener,
        };
        let emit = get(context, target, "emit")?;
        let name = context.string_rooted("removeListener");
        context.call_rooted(emit, target, &[name, event, listener])?;
    }
    Ok(())
}

/// The `(events, record)` pair `event` has on `target`, or `None` when it has no listener.
fn stored_entry(
    context: &mut NativeContext<'_>,
    target: RootId,
    event: RootId,
) -> Result<Option<(RootId, RootId)>, RootedError> {
    let events = get(context, target, "_events")?;
    if is_undefined(context, events) {
        return Ok(None);
    }
    let record = context.get_property_rooted(events, event)?;
    if is_undefined(context, record) {
        return Ok(None);
    }
    Ok(Some((events, record)))
}

/// Whether a stored entry is `listener` itself or a wrapper whose `listener` is it.
fn record_matches(
    context: &mut NativeContext<'_>,
    record: RootId,
    listener: RootId,
) -> Result<bool, RootedError> {
    if context.strict_equal_rooted(record, listener)? {
        return Ok(true);
    }
    let original = get(context, record, "listener")?;
    context.strict_equal_rooted(original, listener)
}

/// Removes the event's only entry, the listener or its wrapper, and notifies `removeListener`.
fn remove_sole_record(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    events: RootId,
    event: RootId,
    record: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    event_removed(context, data, target, events, event)?;
    notify_removed(
        context,
        target,
        events,
        event,
        RemovedListener::Record {
            record,
            requested: listener,
        },
    )
}

/// Removes the last matching entry of an event's listener list and notifies `removeListener`.
fn remove_from_record(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    events: RootId,
    event: RootId,
    record: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    if context.is_callable_rooted(record)? {
        return Ok(());
    }
    let record = mutable_record(context, data, events, event, record)?;
    let Some(position) = last_matching_index(context, record, listener)? else {
        return Ok(());
    };
    remove_entry_at(context, record, position)?;
    collapse_single_entry(context, events, event, record)?;
    notify_removed(
        context,
        target,
        events,
        event,
        RemovedListener::Argument(listener),
    )
}

/// The `length` of an array-like record, as a count.
fn record_length(context: &mut NativeContext<'_>, record: RootId) -> Result<usize, RootedError> {
    let length = get(context, record, "length")?;
    Ok(context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or_default() as usize)
}

/// The last index of `record` holding `listener` or a wrapper that names it.
fn last_matching_index(
    context: &mut NativeContext<'_>,
    record: RootId,
    listener: RootId,
) -> Result<Option<usize>, RootedError> {
    let length = record_length(context, record)?;
    for index in (0..length).rev() {
        let current = get(context, record, &index.to_string())?;
        if context.strict_equal_rooted(current, listener)? {
            return Ok(Some(index));
        }
        let original = get(context, current, "listener")?;
        if context.strict_equal_rooted(original, listener)? {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// Removes the entry at `position`: the front is shifted off, any other entry closes its gap.
fn remove_entry_at(
    context: &mut NativeContext<'_>,
    record: RootId,
    position: usize,
) -> Result<(), RootedError> {
    if position == 0 {
        let shift = get(context, record, "shift")?;
        context.call_rooted(shift, record, &[])?;
    } else {
        close_gap_at(context, record, position)?;
    }
    Ok(())
}

/// Moves each entry after `position` down one slot, then pops the vacated last slot.
fn close_gap_at(
    context: &mut NativeContext<'_>,
    record: RootId,
    position: usize,
) -> Result<(), RootedError> {
    let mut index = position;
    loop {
        let length = get(context, record, "length")?;
        let next_index = context.number((index + 1) as f64);
        if !context.greater_than_rooted(length, next_index)? {
            break;
        }
        let next = get(context, record, &(index + 1).to_string())?;
        context.assign_named_property_rooted(record, &index.to_string(), next)?;
        index += 1;
    }
    let pop = get(context, record, "pop")?;
    context.call_rooted(pop, record, &[])?;
    Ok(())
}

/// After a removal, an event left with one entry stores that entry directly.
fn collapse_single_entry(
    context: &mut NativeContext<'_>,
    events: RootId,
    event: RootId,
    record: RootId,
) -> Result<(), RootedError> {
    let length = get(context, record, "length")?;
    let one = context.number(1.0);
    if context.strict_equal_rooted(length, one)? {
        let current = get(context, record, "0")?;
        context.assign_property_rooted(events, event, current)?;
    }
    Ok(())
}

/// Remove the most recent matching callback, retaining other identical entries.
pub(crate) fn remove_listener(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let target = args.first().copied().unwrap_or(missing);
    let event = args.get(1).copied().unwrap_or(missing);
    let listener = args.get(THIRD_ARGUMENT).copied().unwrap_or(missing);
    validate_listener(context, listener)?;
    let Some((events, record)) = stored_entry(context, target, event)? else {
        return Ok(target);
    };
    let data = context.host_function_data()?;
    if record_matches(context, record, listener)? {
        remove_sole_record(context, data, target, events, event, record, listener)?;
    } else {
        remove_from_record(context, data, target, events, event, record, listener)?;
    }
    Ok(target)
}

fn reset_listener_store(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
) -> Result<(), RootedError> {
    let events = context.null_object_rooted()?;
    context.assign_named_property_rooted(target, "_events", events)?;
    let zero = context.number(0.0);
    context.assign_named_property_rooted(target, "_eventsCount", zero)?;
    let key = get(context, data, "shapeKey")?;
    let no = context.boolean(false);
    context.assign_property_rooted(target, key, no)
}

/// Removes `event`'s listeners while no `removeListener` observer is registered.
fn remove_unobserved(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    events: RootId,
    event: RootId,
    provided: bool,
) -> Result<(), RootedError> {
    if !provided {
        return reset_listener_store(context, data, target);
    }
    drop_unobserved_record(context, data, target, events, event)?;
    let key = get(context, data, "shapeKey")?;
    let no = context.boolean(false);
    context.assign_property_rooted(target, key, no)
}

/// Decrements the emitter's `_eventsCount` and returns the new count.
fn decrement_event_count(
    context: &mut NativeContext<'_>,
    target: RootId,
) -> Result<RootId, RootedError> {
    let count = get(context, target, "_eventsCount")?;
    let next = context.numeric_update_rooted(count, true)?;
    context.assign_named_property_rooted(target, "_eventsCount", next)?;
    Ok(next)
}

/// Deletes `event` from the store through the shared `delete` operation, with no receiver.
fn delete_event_entry(
    context: &mut NativeContext<'_>,
    data: RootId,
    events: RootId,
    event: RootId,
) -> Result<(), RootedError> {
    let delete = get(context, data, "delete")?;
    let missing = context.undefined();
    context.call_rooted(delete, missing, &[events, event])?;
    Ok(())
}

/// Drops `event`'s record from an unobserved store; the store is replaced once no event is left.
fn drop_unobserved_record(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    events: RootId,
    event: RootId,
) -> Result<(), RootedError> {
    let record = context.get_property_rooted(events, event)?;
    if is_undefined(context, record) {
        return Ok(());
    }
    let next = decrement_event_count(context, target)?;
    let zero = context.number(0.0);
    if context.strict_equal_rooted(next, zero)? {
        let fresh = context.null_object_rooted()?;
        context.assign_named_property_rooted(target, "_events", fresh)?;
    } else {
        delete_event_entry(context, data, events, event)?;
    }
    Ok(())
}

/// Removes each entry of an event's listener array, last first, through `removeListener`.
fn remove_each_entry(
    context: &mut NativeContext<'_>,
    target: RootId,
    event: RootId,
    record: RootId,
) -> Result<(), RootedError> {
    let length = record_length(context, record)?;
    for index in (0..length).rev() {
        let listener = get(context, record, &index.to_string())?;
        let remove = get(context, target, "removeListener")?;
        context.call_rooted(remove, target, &[event, listener])?;
    }
    Ok(())
}

/// Removes one event's listeners from a store with observers: a single listener or each entry.
fn remove_observed_event(
    context: &mut NativeContext<'_>,
    target: RootId,
    events: RootId,
    event: RootId,
) -> Result<(), RootedError> {
    let record = context.get_property_rooted(events, event)?;
    if context.is_callable_rooted(record)? {
        let remove = get(context, target, "removeListener")?;
        context.call_rooted(remove, target, &[event, record])?;
    } else if !is_undefined(context, record) {
        remove_each_entry(context, target, event, record)?;
    }
    Ok(())
}

/// Removes every event's listeners from a store with observers, then resets the store.
fn remove_all_observed(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    events: RootId,
) -> Result<(), RootedError> {
    let name = context.string_rooted("removeListener");
    for key in context.own_keys_rooted(events)? {
        if context.strict_equal_rooted(key, name)? {
            continue;
        }
        let remove_all = get(context, target, "removeAllListeners")?;
        context.call_rooted(remove_all, target, &[key])?;
    }
    let remove_all = get(context, target, "removeAllListeners")?;
    context.call_rooted(remove_all, target, &[name])?;
    reset_listener_store(context, data, target)
}

/// Removes listeners from a store with a `removeListener` observer: the named event's, or all.
fn remove_observed(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    events: RootId,
    event: RootId,
    provided: bool,
) -> Result<(), RootedError> {
    if provided {
        remove_observed_event(context, target, events, event)
    } else {
        remove_all_observed(context, data, target, events)
    }
}

/// Bulk removal has its own numeric update rule and public notification order.
pub(crate) fn remove_all_listeners(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let target = args.first().copied().unwrap_or(missing);
    let event = args.get(1).copied().unwrap_or(missing);
    let provided = args.get(THIRD_ARGUMENT).copied().unwrap_or(missing);
    let provided = context.truthy_rooted(provided)?;
    let events = get(context, target, "_events")?;
    if is_undefined(context, events) {
        return Ok(target);
    }
    let data = context.host_function_data()?;
    let notification = get(context, events, "removeListener")?;
    if is_undefined(context, notification) {
        remove_unobserved(context, data, target, events, event, provided)?;
    } else {
        remove_observed(context, data, target, events, event, provided)?;
    }
    Ok(target)
}
