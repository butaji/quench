//! `util` abort helpers: the transferable abort objects and `util.aborted`.

use super::*;

/// `util.transferableAbortSignal(signal)`.
pub(crate) fn transferable_abort_signal(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let signal = arg(c, args, 0);
    let global = c.global_root()?;
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("eventGlobalsInitialize");
    let class = get(c, global, "AbortSignal")?;
    if !c.is_object_rooted(signal)? || !c.instance_of_rooted(signal, class)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            signal,
            "signal",
            "AbortSignal",
        )?);
    }
    Ok(signal)
}

/// `util.transferableAbortController()`.
pub(crate) fn transferable_abort_controller(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("eventGlobalsInitialize");
    let class = get(c, global, "AbortController")?;
    c.construct_rooted(class, class, &[])
}

/// `util.aborted(signal, resource)` (lib/internal/abort_controller.js, an async function):
/// a promise that resolves with the `abort` event once `signal` aborts, at once if it has;
/// an invalid argument rejects it.
pub(crate) fn aborted(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let promise = c.pending_promise_rooted()?;
    if let Err(error) = settle_aborted(c, promise, args) {
        let Some(exception) = error.exception else {
            return Err(error);
        };
        c.reject_promise_rooted(promise, exception)?;
    }
    Ok(promise)
}

fn settle_aborted(
    c: &mut Context<'_>,
    promise: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let signal = arg(c, args, 0);
    let resource = arg(c, args, 1);
    validate_abort_arguments(c, signal, resource)?;
    let is_aborted = get(c, signal, "aborted")?;
    if c.truthy_rooted(is_aborted)? {
        let undefined = c.undefined();
        return c.resolve_promise_rooted(promise, undefined).map(drop);
    }
    listen_for_abort(c, promise, signal)
}

/// `validateAbortSignal(signal)` and `validateObject(resource, ...)` for `util.aborted`.
fn validate_abort_arguments(
    c: &mut Context<'_>,
    signal: RootId,
    resource: RootId,
) -> Result<(), RootedError> {
    if c.rooted_value(signal)
        .is_some_and(|value| value.is_undefined())
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            signal,
            "signal",
            "AbortSignal",
        )?);
    }
    crate::modules::util_shared_vm::validate_abort_signal(c, signal, "signal")?;
    // `validateObject(resource, 'resource', kValidateObjectAllowObjects)`: arrays and
    // functions pass.
    if !c.is_object_rooted(resource)? && !c.is_callable_rooted(resource)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, resource, "resource", "Object",
        )?);
    }
    Ok(())
}

/// Resolves `promise` with the `abort` event of `signal`, once.
fn listen_for_abort(
    c: &mut Context<'_>,
    promise: RootId,
    signal: RootId,
) -> Result<(), RootedError> {
    let resolve = c.host_function_with_data(
        crate::host::shared_vm::operation!("utilAbortedResolve"),
        promise,
    )?;
    let api = node_state(c)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventTarget API missing"))?;
    // `{ once: true, [kResistStopPropagation]: true }`.
    let options = get(c, api, "abortListenerOptions")?;
    let add = get(c, signal, "addEventListener")?;
    let kind = c.string_rooted("abort");
    c.call_rooted(add, signal, &[kind, resolve, options])?;
    Ok(())
}

pub(crate) fn aborted_resolve(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let promise = c.host_function_data()?;
    let event = arg(c, args, 0);
    c.resolve_promise_rooted(promise, event)?;
    Ok(c.undefined())
}
