//! `events.once` and `events.on`: an emitter's events as a promise and as an async iterator,
//! over EventEmitters and EventTargets alike (`eventTargetAgnosticAddListener`).
use crate::modules::node_errors_shared_vm::{ABORTED, AbortLayout, Cause, abort_error};
use super::event_target_shared_vm::{api, flag, put_flag};
use crate::modules::js::{arg, get, is_nullish, is_undefined, put, Context};
use quench_runtime::{RootId, RootedError};

/// The argument position of `once`'s and `on`'s `options`.
const EMITTER_OPTIONS_ARG: usize = 2;

use crate::modules::keys::ABORT_EVENT;
use crate::modules::keys::ERROR_EVENT;

#[path = "events_once_shared_vm/iterator.rs"]
mod iterator;

pub(crate) use iterator::{
    on, on_abort, on_close, on_error, on_event, on_next, on_return, on_throw,
};

/// The fields of a pending `once` and of an `on` iterator.
mod field {
    pub(super) const EMITTER: &str = "emitter";
    pub(crate) use crate::modules::keys::NAME;
    pub(crate) use crate::modules::keys::PROMISE;
    pub(crate) use crate::modules::keys::SIGNAL;
    pub(super) const SETTLED: &str = "settled";
    pub(super) const RESOLVER: &str = "resolver";
    pub(super) const ERROR_LISTENER: &str = "errorListener";
    pub(super) const ABORT_LISTENER: &str = "abortListener";
    pub(super) const EVENTS: &str = "events";
    pub(crate) use crate::modules::keys::ERROR;
    pub(crate) use crate::modules::keys::WAITERS;
    pub(super) const HAS_ERROR: &str = "hasError";
    pub(super) const FINISHED: &str = "finished";
    pub(super) const PAUSED: &str = "paused";
    pub(super) const HIGH: &str = "highWaterMark";
    pub(super) const LOW: &str = "lowWaterMark";
    pub(super) const LISTENERS: &str = "listeners";
    pub(super) const DISPOSABLE: &str = "disposable";
}

fn callable(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
) -> Result<Option<RootId>, RootedError> {
    let method = get(c, object, name)?;
    Ok(c.is_callable_rooted(method)?.then_some(method))
}

fn invalid_emitter(c: &mut Context<'_>, emitter: RootId) -> RootedError {
    match crate::modules::util_shared_vm::argument_type_error(c, emitter, "emitter", "EventEmitter")
    {
        Ok(error) | Err(error) => error,
    }
}

/// `eventTargetAgnosticAddListener`: `on`/`once` of an EventEmitter, else `addEventListener`
/// with `{ once, [kResistStopPropagation] }` when `once`.
fn add_listener(
    c: &mut Context<'_>,
    emitter: RootId,
    name: RootId,
    listener: RootId,
    once: bool,
) -> Result<(), RootedError> {
    if callable(c, emitter, "on")?.is_some() {
        let method = get(c, emitter, if once { "once" } else { "on" })?;
        c.call_rooted(method, emitter, &[name, listener])?;
    } else if let Some(add) = callable(c, emitter, "addEventListener")? {
        let options = if once {
            let data = api(c)?;
            get(c, data, "abortListenerOptions")?
        } else {
            c.undefined()
        };
        c.call_rooted(add, emitter, &[name, listener, options])?;
    } else {
        return Err(invalid_emitter(c, emitter));
    }
    Ok(())
}

/// `eventTargetAgnosticRemoveListener`.
fn remove_listener(
    c: &mut Context<'_>,
    emitter: RootId,
    name: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    if let Some(remove) = callable(c, emitter, "removeListener")? {
        c.call_rooted(remove, emitter, &[name, listener])?;
    } else if let Some(remove) = callable(c, emitter, "removeEventListener")? {
        c.call_rooted(remove, emitter, &[name, listener])?;
    } else {
        return Err(invalid_emitter(c, emitter));
    }
    Ok(())
}

/// `validateObject(options, 'options')` and the `signal` option's validation; the signal.
fn options_signal(c: &mut Context<'_>, options: RootId) -> Result<RootId, RootedError> {
    if is_undefined(c, options) {
        return Ok(options);
    }
    let valid = c.is_object_rooted(options)?
        && !c.is_callable_rooted(options)?
        && !c.is_array_rooted(options)?;
    if !valid || is_nullish(c, options) {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    let signal = get(c, options, field::SIGNAL)?;
    crate::modules::util_shared_vm::validate_abort_signal(c, signal, "options.signal")?;
    Ok(signal)
}

fn signal_aborted(c: &mut Context<'_>, signal: RootId) -> Result<bool, RootedError> {
    Ok(!is_nullish(c, signal) && crate::modules::abort_controller_shared_vm::aborted(c, signal)?)
}

fn string(c: &mut Context<'_>, text: &str) -> RootId {
    c.string_rooted(text)
}

/// Whether the event `name` is `error`.
fn is_error_name(c: &mut Context<'_>, name: RootId) -> Result<bool, RootedError> {
    Ok(c.string_text(name)?.is_some_and(|text| text == ERROR_EVENT))
}

/// `once(emitter, name, options)`: a promise of the next `name` event's arguments, rejected
/// by an `error` event of an EventEmitter or by the signal's abort.
pub(crate) fn once(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let promise = c.pending_promise_rooted()?;
    if let Err(error) = start_once(c, promise, args) {
        let Some(reason) = error.exception else {
            return Err(error);
        };
        c.reject_promise_rooted(promise, reason)?;
    }
    Ok(promise)
}

fn start_once(c: &mut Context<'_>, promise: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let emitter = arg(c, args, 0);
    let name = arg(c, args, 1);
    let options = arg(c, args, EMITTER_OPTIONS_ARG);
    let signal = options_signal(c, options)?;
    if signal_aborted(c, signal)? {
        let error = abort_error(c, ABORTED, AbortLayout::NameCode, Some(Cause::EnumerableReason(signal)), None)?;
        return Err(c.throw(error));
    }
    let state = once_state(c, emitter, name, signal, promise)?;
    let resolver = get(c, state, field::RESOLVER)?;
    let error_listener = get(c, state, field::ERROR_LISTENER)?;
    let abort_listener = get(c, state, field::ABORT_LISTENER)?;
    add_listener(c, emitter, name, resolver, true)?;
    if !is_error_name(c, name)? {
        if let Some(once) = callable(c, emitter, "once")? {
            let event = string(c, ERROR_EVENT);
            c.call_rooted(once, emitter, &[event, error_listener])?;
        }
    }
    if !is_nullish(c, signal) {
        let event = string(c, ABORT_EVENT);
        add_listener(c, signal, event, abort_listener, true)?;
    }
    Ok(())
}

/// The state a pending `once` keeps: its emitter, event, signal and promise, its settle flag,
/// and the three listeners that settle it.
fn once_state(
    c: &mut Context<'_>,
    emitter: RootId,
    name: RootId,
    signal: RootId,
    promise: RootId,
) -> Result<RootId, RootedError> {
    let state = c.null_object_rooted()?;
    for (key, value) in [
        (field::EMITTER, emitter),
        (field::NAME, name),
        (field::SIGNAL, signal),
        (field::PROMISE, promise),
    ] {
        put(c, state, key, value)?;
    }
    put_flag(c, state, field::SETTLED, false)?;
    let resolver = c.host_function_with_data(
        crate::host::shared_vm::operation!("eventsOnceResolve"),
        state,
    )?;
    let error_listener =
        c.host_function_with_data(crate::host::shared_vm::operation!("eventsOnceError"), state)?;
    let abort_listener = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("eventsOnceAbort"),
        "abortListener",
        state,
    )?;
    put(c, state, field::RESOLVER, resolver)?;
    put(c, state, field::ERROR_LISTENER, error_listener)?;
    put(c, state, field::ABORT_LISTENER, abort_listener)?;
    Ok(state)
}

/// Settles a pending `once` exactly once.
fn settle_once(
    c: &mut Context<'_>,
    state: RootId,
    outcome: Result<RootId, RootId>,
) -> Result<RootId, RootedError> {
    if !flag(c, state, field::SETTLED)? {
        put_flag(c, state, field::SETTLED, true)?;
        let promise = get(c, state, field::PROMISE)?;
        match outcome {
            Ok(value) => c.resolve_promise_rooted(promise, value)?,
            Err(reason) => c.reject_promise_rooted(promise, reason)?,
        }
    }
    Ok(c.undefined())
}

fn remove_abort(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let signal = get(c, state, field::SIGNAL)?;
    if !is_nullish(c, signal) {
        let listener = get(c, state, field::ABORT_LISTENER)?;
        let event = string(c, ABORT_EVENT);
        remove_listener(c, signal, event, listener)?;
    }
    Ok(())
}

/// The event's listener: resolves with its arguments.
pub(crate) fn once_resolve(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let emitter = get(c, state, field::EMITTER)?;
    if let Some(remove) = callable(c, emitter, "removeListener")? {
        let event = string(c, ERROR_EVENT);
        let listener = get(c, state, field::ERROR_LISTENER)?;
        c.call_rooted(remove, emitter, &[event, listener])?;
    }
    remove_abort(c, state)?;
    let values = c.array_rooted(args)?;
    settle_once(c, state, Ok(values))
}

/// The EventEmitter's `error` listener: rejects with the error.
pub(crate) fn once_error(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let emitter = get(c, state, field::EMITTER)?;
    let name = get(c, state, field::NAME)?;
    let resolver = get(c, state, field::RESOLVER)?;
    let remove = get(c, emitter, "removeListener")?;
    c.call_rooted(remove, emitter, &[name, resolver])?;
    remove_abort(c, state)?;
    let error = arg(c, args, 0);
    settle_once(c, state, Err(error))
}

/// The signal's listener: rejects with an `AbortError`.
pub(crate) fn once_abort(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let emitter = get(c, state, field::EMITTER)?;
    let name = get(c, state, field::NAME)?;
    let resolver = get(c, state, field::RESOLVER)?;
    remove_listener(c, emitter, name, resolver)?;
    let event = string(c, ERROR_EVENT);
    let error_listener = get(c, state, field::ERROR_LISTENER)?;
    remove_listener(c, emitter, event, error_listener)?;
    let signal = get(c, state, field::SIGNAL)?;
    let error = abort_error(c, ABORTED, AbortLayout::NameCode, Some(Cause::EnumerableReason(signal)), None)?;
    settle_once(c, state, Err(error))
}
