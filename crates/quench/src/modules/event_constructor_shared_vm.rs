//! Callable EventEmitter construction and the canonical capture policy.

use crate::modules::js::{get, is_nullish, node_state};
use quench_runtime::{NativeContext, RootId, RootedError};
/// The emitter configuration's members that `install` fixes: the private capture key and the
/// EventEmitter constructor, retained once instead of read per use.
#[derive(Clone, Copy)]
pub(crate) struct EmitterKeys {
    capture: RootId,
    constructor: RootId,
}

fn emitter_keys(context: &mut NativeContext<'_>, data: RootId) -> Result<EmitterKeys, RootedError> {
    let state = node_state(context);
    if let Some(keys) = state.borrow().apis.emitter_keys {
        return Ok(keys);
    }
    let capture = get(context, data, "captureKey")?;
    let constructor = get(context, data, "emitterCtor")?;
    let keys = EmitterKeys {
        capture: context.retain(capture)?,
        constructor: context.retain(constructor)?,
    };
    state.borrow_mut().apis.emitter_keys = Some(keys);
    Ok(keys)
}

fn capture_default(context: &mut NativeContext<'_>, data: RootId) -> Result<RootId, RootedError> {
    let keys = emitter_keys(context, data)?;
    let prototype = get(context, keys.constructor, "prototype")?;
    context.get_property_rooted(prototype, keys.capture)
}
fn validate_boolean(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if context
        .rooted_value(value)
        .is_some_and(|value| value.as_bool().is_some())
    {
        return Ok(());
    }
    Err(super::util_shared_vm::argument_type_error(
        context, value, name, "boolean",
    )?)
}

pub(crate) fn install(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let data = node_state(context)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("emitter configuration missing"))?;
    let global = context.global_root()?;
    let constructor = get(context, global, "__nodeEventEmitter")?;
    context.assign_named_property_rooted(data, "emitterCtor", constructor)?;
    define_emitter_prototype_fields(context, data, constructor)?;
    define_capture_rejections(context, data, constructor)
}

/// Defines the EventEmitter prototype's own state fields and the private capture key.
fn define_emitter_prototype_fields(
    context: &mut NativeContext<'_>,
    data: RootId,
    constructor: RootId,
) -> Result<(), RootedError> {
    let prototype = get(context, constructor, "prototype")?;
    let zero = context.number(0.0);
    let undefined = context.undefined();
    for (name, value) in [
        ("_events", undefined),
        ("_eventsCount", zero),
        ("_maxListeners", undefined),
    ] {
        let key = context.string_rooted(name);
        context.define_data_property_rooted(prototype, key, value, true, true, true)?;
    }
    let key = get(context, data, "captureKey")?;
    let no = context.boolean(false);
    context.define_data_property_rooted(prototype, key, no, true, false, false)?;
    Ok(())
}

/// Defines `EventEmitter.captureRejections` as the accessor pair that reads and writes the
/// canonical capture default.
fn define_capture_rejections(
    context: &mut NativeContext<'_>,
    data: RootId,
    constructor: RootId,
) -> Result<(), RootedError> {
    let descriptor = context.null_object_rooted()?;
    for (name, operation) in [
        (
            "get",
            crate::host::shared_vm::operation!("emitterCaptureDefaultGet"),
        ),
        (
            "set",
            crate::host::shared_vm::operation!("emitterCaptureDefaultSet"),
        ),
    ] {
        let accessor = context.host_function_named_with_data(operation, name, data)?;
        context.assign_named_property_rooted(descriptor, name, accessor)?;
    }
    let yes = context.boolean(true);
    context.assign_named_property_rooted(descriptor, "enumerable", yes)?;
    let key = context.string_rooted("captureRejections");
    context.define_property_descriptor_rooted(constructor, key, descriptor)?;
    Ok(())
}

/// The `options.captureRejections` check of `EventEmitter.init`: a non-boolean throws Node's
/// argument type error.
pub(crate) fn validate_capture_rejections(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    validate_boolean(context, value, "options.captureRejections")?;
    Ok(context.undefined())
}

pub(crate) fn default_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    capture_default(context, data)
}
pub(crate) fn default_set(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    validate_boolean(context, value, "EventEmitter.captureRejections")?;
    let data = context.host_function_data()?;
    let constructor = get(context, data, "emitterCtor")?;
    let prototype = get(context, constructor, "prototype")?;
    let key = get(context, data, "captureKey")?;
    context.assign_property_rooted(prototype, key, value)?;
    Ok(context.undefined())
}

/// Metadata transitions follow creation/removal of the event's canonical record.
pub(crate) fn event_added(
    context: &mut NativeContext<'_>,
    target: RootId,
) -> Result<(), RootedError> {
    let count = get(context, target, "_eventsCount")?;
    let next = context.numeric_update_rooted(count, false)?;
    context.assign_named_property_rooted(target, "_eventsCount", next)
}
pub(super) fn event_removed(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    events: RootId,
    event: RootId,
) -> Result<(), RootedError> {
    let count = get(context, target, "_eventsCount")?;
    let one = context.number(1.0);
    let next = context.subtract_rooted(count, one)?;
    context.assign_named_property_rooted(target, "_eventsCount", next)?;
    let key = get(context, data, "shapeKey")?;
    let shape = context.get_property_rooted(target, key)?;
    let zero = context.number(0.0);
    if context.truthy_rooted(shape)? {
        let undefined = context.undefined();
        context.assign_property_rooted(events, event, undefined)?;
    } else if context.strict_equal_rooted(next, zero)? {
        let events = context.null_object_rooted()?;
        context.assign_named_property_rooted(target, "_events", events)?;
    } else {
        let delete = get(context, data, "delete")?;
        let undefined = context.undefined();
        context.call_rooted(delete, undefined, &[events, event])?;
    }
    Ok(())
}

/// Node observes thenables only while the emitter's private capture flag is set.
pub(super) fn capture_result(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    result: RootId,
    event: RootId,
    event_args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    if is_nullish(context, result) {
        return Ok(undefined);
    }
    let key = get(context, data, "captureKey")?;
    let enabled = context.get_property_rooted(target, key)?;
    if !context.truthy_rooted(enabled)? {
        return Ok(undefined);
    }
    let captured = attach_rejection(context, [data, target, result, event], event_args);
    match captured {
        Ok(value) => Ok(value),
        Err(error) => {
            let exception = if let Some(exception) = error.exception {
                exception
            } else {
                context.error_rooted(&error.to_string())?
            };
            let emit = get(context, target, "emit")?;
            let event = context.string_rooted("error");
            context.call_rooted(emit, target, &[event, exception])
        }
    }
}
/// Subscribes `emitterCaptureRejected` to the promise-like `result` of a listener.
fn attach_rejection(
    context: &mut NativeContext<'_>,
    [data, target, result, event]: [RootId; 4],
    event_args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let then = get(context, result, "then")?;
    if context.is_callable_rooted(then)? {
        let arguments = context.array_rooted(event_args)?;
        let callback_data = context.array_rooted(&[data, target, event, arguments])?;
        let rejected = context.host_function_with_data(
            crate::host::shared_vm::operation!("emitterCaptureRejected"),
            callback_data,
        )?;
        context.call_rooted(then, result, &[undefined, rejected])?;
    }
    Ok(undefined)
}
pub(crate) fn capture_rejected(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let callback = context.host_function_with_data(
        crate::host::shared_vm::operation!("emitterCaptureDeliver"),
        data,
    )?;
    let undefined = context.undefined();
    let error = args.first().copied().unwrap_or(undefined);
    super::shared_event_loop::queue_next_tick(context, callback, undefined, &[error])?;
    Ok(undefined)
}
pub(crate) fn capture_deliver(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let callback_data = context.host_function_data()?;
    let data = get(context, callback_data, "0")?;
    let target = get(context, callback_data, "1")?;
    let event = get(context, callback_data, "2")?;
    let event_args = get(context, callback_data, "3")?;
    let error = args.first().copied().unwrap_or(undefined);
    let rejection_key = get(context, data, "rejectionKey")?;
    let rejection = context.get_property_rooted(target, rejection_key)?;
    if context.is_callable_rooted(rejection)? {
        return call_rejection(context, target, rejection_key, [error, event], event_args);
    }
    emit_error_uncaptured(context, data, target, error)
}

/// Calls the target's rejection listener with the error, the event and its arguments.
fn call_rejection(
    context: &mut NativeContext<'_>,
    target: RootId,
    rejection_key: RootId,
    [error, event]: [RootId; 2],
    event_args: RootId,
) -> Result<RootId, RootedError> {
    let rejection = context.get_property_rooted(target, rejection_key)?;
    let length = get(context, event_args, "length")?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or_default() as usize;
    let mut arguments = vec![error, event];
    for index in 0..length {
        arguments.push(get(context, event_args, &index.to_string())?);
    }
    context.call_rooted(rejection, target, &arguments)
}

/// Emits `error` on the target with its capture flag cleared, restoring the flag afterwards.
fn emit_error_uncaptured(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    error: RootId,
) -> Result<RootId, RootedError> {
    let key = get(context, data, "captureKey")?;
    let previous = context.get_property_rooted(target, key)?;
    let no = context.boolean(false);
    context.assign_property_rooted(target, key, no)?;
    let result: Result<RootId, RootedError> = (|| {
        let emit = get(context, target, "emit")?;
        let error_event = context.string_rooted("error");
        context.call_rooted(emit, target, &[error_event, error])
    })();
    if let Err(cleanup) = context.assign_property_rooted(target, key, previous) {
        if let Err(error) = result {
            if let Some(exception) = error.exception {
                context.release_root(exception);
            }
        }
        return Err(cleanup);
    }
    result
}

crate::host::startup_snapshot::host_snap_struct!(EmitterKeys {
    capture,
    constructor
});
