//! EventEmitter dispatch: `emit` over the canonical listener store, and the unhandled-error
//! path of `error` events.
use super::*;
use crate::modules::node_errors_shared_vm::{Plain, plain_coded};

/// Dispatch from the canonical store.
pub(crate) fn emit(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let target = args.first().copied().unwrap_or(missing);
    let event = args.get(1).copied().unwrap_or(missing);
    let arguments = args.get(THIRD_ARGUMENT).copied().unwrap_or(missing);
    let error = error_event_name(context)?;
    if !context.strict_equal_rooted(event, error)? {
        let events = get(context, target, "_events")?;
        if is_undefined(context, events) {
            return Ok(context.boolean(false));
        }
        let record = context.get_property_rooted(events, event)?;
        return emit_listeners(context, missing, &[target, event, arguments, record]);
    }
    let data = context.host_function_data()?;
    let events = get(context, target, "_events")?;
    if !is_undefined(context, events) {
        let monitor_key = get(context, data, "monitorKey")?;
        let monitor = context.get_property_rooted(events, monitor_key)?;
        if !is_undefined(context, monitor) {
            // Node dispatches through the public emit hook, including overrides.
            let public_emit = get(context, target, "emit")?;
            let mut values = vec![monitor_key];
            values.extend(listener_arguments(context, arguments)?);
            context.call_rooted(public_emit, target, &values)?;
        }
    }
    let listeners = if is_undefined(context, events) {
        missing
    } else {
        context.get_property_rooted(events, event)?
    };
    unhandled_or_dispatch(context, target, event, arguments, listeners)
}

/// How an `'error'` event with no listener left to take it is settled.
enum ErrorDisposition {
    /// The listeners take the event.
    Dispatch,
    /// Only internal listeners of a destroyed stream remain: they run, then the error throws.
    InternalOnly,
    /// No listener is registered: the error throws.
    Unhandled,
}

/// The listeners of an event: none, the one function, or the array of them.
fn listener_values(
    context: &mut NativeContext<'_>,
    listeners: RootId,
) -> Result<Vec<RootId>, RootedError> {
    if is_undefined(context, listeners) {
        Ok(Vec::new())
    } else if context.is_array_rooted(listeners)? {
        entries(context, listeners)
    } else {
        Ok(vec![listeners])
    }
}

/// The arguments an event was emitted with: none, or the list.
fn emitted_arguments(
    context: &mut NativeContext<'_>,
    arguments: RootId,
) -> Result<Vec<RootId>, RootedError> {
    if is_undefined(context, arguments) {
        return Ok(Vec::new());
    }
    entries(context, arguments)
}

/// Whether the stream that owns `target` has been destroyed.
fn stream_owner_destroyed(
    context: &mut NativeContext<'_>,
    target: RootId,
) -> Result<bool, RootedError> {
    let owner_key = symbol_for(context, STREAM_OWNER)?;
    let owner = context.get_property_rooted(target, owner_key)?;
    if !context.is_object_rooted(owner)? {
        return Ok(false);
    }
    let destroyed = get(context, owner, "destroyed")?;
    let yes = context.boolean(true);
    context.strict_equal_rooted(destroyed, yes)
}

/// Whether every listener is marked internal (`__quenchInternal`), stopping at the first that is not.
fn only_internal_listeners(
    context: &mut NativeContext<'_>,
    values: &[RootId],
) -> Result<bool, RootedError> {
    for listener in values {
        let flag = get(context, *listener, "__quenchInternal")?;
        let yes = context.boolean(true);
        if !context.strict_equal_rooted(flag, yes)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Settles an `'error'` event against its listeners: they dispatch, unless only the internal
/// listeners of a destroyed stream remain.
fn error_disposition(
    context: &mut NativeContext<'_>,
    target: RootId,
    values: &[RootId],
) -> Result<ErrorDisposition, RootedError> {
    if values.is_empty() {
        return Ok(ErrorDisposition::Unhandled);
    }
    if !only_internal_listeners(context, values)? || !stream_owner_destroyed(context, target)? {
        return Ok(ErrorDisposition::Dispatch);
    }
    Ok(ErrorDisposition::InternalOnly)
}

/// Calls the internal listeners of a destroyed stream with the emitted arguments.
fn call_internal_listeners(
    context: &mut NativeContext<'_>,
    target: RootId,
    values: &[RootId],
    call_arguments: &[RootId],
) -> Result<(), RootedError> {
    for listener in values {
        if context.is_callable_rooted(*listener)? {
            context.call_rooted(*listener, target, call_arguments)?;
        }
    }
    Ok(())
}

/// The `ERR_UNHANDLED_ERROR` that an unhandled non-Error value throws, as the thrown error.
fn unhandled_error(
    context: &mut NativeContext<'_>,
    error: RootId,
) -> Result<RootedError, RootedError> {
    let detail =
        crate::modules::console_format_shared_vm::inspect(context, error, Default::default())?;
    let unhandled = plain_coded(
        context,
        Plain::Error,
        crate::modules::codes::UNHANDLED_ERROR,
        &format!("Unhandled error. ({detail})"),
    )?;
    context.assign_named_property_rooted(unhandled, "context", error)?;
    Ok(context.throw(unhandled))
}

/// Throws the first emitted argument: an Error as it is, anything else inside `ERR_UNHANDLED_ERROR`.
fn throw_error_event(
    context: &mut NativeContext<'_>,
    call_arguments: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let error = call_arguments.first().copied().unwrap_or(missing);
    if context.is_error_rooted(error)? {
        return Err(context.throw(error));
    }
    Err(unhandled_error(context, error)?)
}

/// Node's `emit` for an event with no listener left to take it: an `'error'` event that no
/// listener (or only internal listeners of a destroyed stream) handles throws its error, or
/// `ERR_UNHANDLED_ERROR` describing a non-Error value; anything else dispatches to its
/// listeners.
fn unhandled_or_dispatch(
    context: &mut NativeContext<'_>,
    target: RootId,
    event: RootId,
    arguments: RootId,
    listeners: RootId,
) -> Result<RootId, RootedError> {
    let values = listener_values(context, listeners)?;
    let error_event = error_event_name(context)?;
    if !context.strict_equal_rooted(event, error_event)? {
        return emit_listeners(context, target, &[target, event, arguments, listeners]);
    }
    let disposition = error_disposition(context, target, &values)?;
    if matches!(disposition, ErrorDisposition::Dispatch) {
        return emit_listeners(context, target, &[target, event, arguments, listeners]);
    }
    let call_arguments = emitted_arguments(context, arguments)?;
    if matches!(disposition, ErrorDisposition::InternalOnly) {
        call_internal_listeners(context, target, &values, &call_arguments)?;
    }
    throw_error_event(context, &call_arguments)
}
