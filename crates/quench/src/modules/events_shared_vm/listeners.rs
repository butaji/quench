//! The listener queries and the abort-listener protocol: `getEventListeners`, `listenerCount`,
//! and `addAbortListener` with its registration and dispose operations.

use super::classes::event_family;
use super::disposable::disposable_factory;
use crate::host::shared_vm::operation;
use crate::modules::js::{Context, arg, get};
use quench_runtime::{RootId, RootedError};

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
    crate::modules::util_shared_vm::argument_type_error(context, emitter, "emitter", expected)
        .unwrap_or_else(|error| error)
}

/// `getEventListeners(emitterOrTarget, type)`: a copy of the listeners in order.
pub(crate) fn get_event_listeners(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let emitter = arg(context, args, 0);
    let event = arg(context, args, 1);
    let method = if crate::modules::event_target_shared_vm::is_object_like(context, emitter)? {
        get(context, emitter, "listeners")?
    } else {
        context.undefined()
    };
    if context.is_callable_rooted(method)? {
        return context.call_rooted(method, emitter, &[event]);
    }
    event_family(context)?;
    if !crate::modules::event_target_shared_vm::is_event_target(context, emitter)? {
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
    let listeners = crate::modules::event_target_shared_vm::listeners(context, emitter, event)?;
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
    let dispose =
        context.host_function_with_data(operation!("abortListenerDispose"), registration)?;
    let data = crate::modules::event_target_shared_vm::api(context)?;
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
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context,
            signal,
            "signal",
            "AbortSignal",
        )?);
    }
    crate::modules::util_shared_vm::validate_abort_signal(context, signal, "signal")?;
    if !context.is_callable_rooted(listener)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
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
    if crate::modules::abort_controller_shared_vm::aborted(context, signal)? {
        let job = context.host_function_with_data(operation!("abortedListenerJob"), listener)?;
        context.queue_microtask_rooted(job, &[])?;
        return context.array_rooted(&[]);
    }
    let data = crate::modules::event_target_shared_vm::api(context)?;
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
