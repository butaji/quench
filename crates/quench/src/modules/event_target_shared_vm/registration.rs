//! `addEventListener` and `removeEventListener`, and the removal an AbortSignal performs when
//! a listener registered with `options.signal` aborts.
use super::registry::{
    add_listener, listener_options, listener_registers, remove_listener, ListenerOptions,
};
use super::target::target_table;
use super::*;
use crate::host::shared_vm::operation;

/// `addEventListener(type, listener, options)`.
pub(crate) fn add_event_listener(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let table = target_table(c, receiver)?;
    if args.len() < LISTENER_CALL_ARITY {
        return Err(missing_args(c, &["type", "listener"]));
    }
    let listener = args[1];
    let options = arg(c, args, LISTENER_OPTIONS_ARG);
    let options = listener_options(c, options)?;
    if !listener_registers(c, listener)? {
        return warn_ignored_listener(c, receiver, args[0], listener);
    }
    let kind = to_dom_string(c, args[0])?;
    if !is_undefined(c, options.signal) {
        if crate::modules::abort_controller_shared_vm::aborted(c, options.signal)? {
            return Ok(c.undefined());
        }
        remove_on_abort(c, receiver, kind, listener, options.capture, options.signal)?;
    }
    add_listener(c, receiver, table, kind, listener, &options)?;
    Ok(c.undefined())
}

/// Node's `AddEventListenerArgumentTypeWarning` for a listener that has no effect; the call
/// then returns undefined.
fn warn_ignored_listener(
    c: &mut Context<'_>,
    target: RootId,
    kind: RootId,
    listener: RootId,
) -> Result<RootId, RootedError> {
    let text = c.to_string(listener)?;
    let message = format!("addEventListener called with {text} which has no effect.");
    let warning = crate::modules::warnings::make(
        c,
        "AddEventListenerArgumentTypeWarning",
        &message,
        &[("target", target), ("type", kind)],
    )?;
    crate::modules::warnings::emit(c, warning)?;
    Ok(c.undefined())
}

/// Registers the abort listener of `signal` that removes `listener` for `kind` from `target`.
fn remove_on_abort(
    c: &mut Context<'_>,
    target: RootId,
    kind: RootId,
    listener: RootId,
    capture: bool,
    signal: RootId,
) -> Result<(), RootedError> {
    let capture = c.boolean(capture);
    let registration = c.array_rooted(&[target, kind, listener, capture])?;
    let remover = c.host_function_with_data(
        operation!("eventTargetSignalRemove"),
        registration,
    )?;
    let signal_options = ListenerOptions {
        once: true,
        resist: true,
        ..ListenerOptions::none(c.undefined())
    };
    let signal_table = target_table(c, signal)?;
    let abort = c.string_rooted("abort");
    add_listener(c, signal, signal_table, abort, remover, &signal_options)?;
    Ok(())
}

/// The abort listener of a registration made with `options.signal`: removes it.
pub(crate) fn signal_remove(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let remover = c.host_function_data()?;
    let values = c.array_like_values_rooted(remover)?;
    let [target, kind, listener, capture] = values[..] else {
        return Err(RootedError::host("signal removal record malformed"));
    };
    let capture = c.truthy_rooted(capture)?;
    remove_listener(c, target, kind, listener, capture)?;
    Ok(c.undefined())
}

/// `removeEventListener(type, listener, options)`: only `options.capture === true` selects
/// a capturing registration, as in Node.
pub(crate) fn remove_event_listener(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    target_table(c, receiver)?;
    if args.len() < LISTENER_CALL_ARITY {
        return Err(missing_args(c, &["type", "listener"]));
    }
    let listener = args[1];
    if !listener_registers(c, listener)? {
        return Ok(c.undefined());
    }
    let kind = to_dom_string(c, args[0])?;
    let options = arg(c, args, LISTENER_OPTIONS_ARG);
    let capture = if is_object_like(c, options)? {
        let capture = get(c, options, "capture")?;
        c.rooted_value(capture).and_then(|value| value.as_bool()) == Some(true)
    } else {
        false
    };
    remove_listener(c, receiver, kind, listener, capture)?;
    Ok(c.undefined())
}
