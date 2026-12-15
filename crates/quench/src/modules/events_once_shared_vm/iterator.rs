//! `events.on`'s async iterator: the queue of event argument lists, the waiting `next()`
//! promises, and the error, abort and close paths that end the iteration.
use crate::modules::node_errors_shared_vm::{ABORTED, AbortLayout, Cause, abort_error};
use super::*;
use crate::modules::stream_shared_vm::iterator_result;
use crate::modules::event_target_shared_vm::{Attrs, FunctionName, Key, Member, Method, MethodData, install_members};

/// `on`'s default low water mark.
const DEFAULT_LOW_WATER_MARK: f64 = 1.0;
const MIN_WATER_MARK: f64 = 1.0;

/// `options[name] ?? options[legacy] ?? fallback`, validated as an integer of at least one.
fn water_mark(
    c: &mut Context<'_>,
    options: RootId,
    name: &str,
    legacy: &str,
    fallback: f64,
) -> Result<f64, RootedError> {
    let mut value = c.undefined();
    if !is_undefined(c, options) {
        for key in [name, legacy] {
            value = get(c, options, key)?;
            if !is_nullish(c, value) {
                break;
            }
        }
    }
    if is_nullish(c, value) {
        value = c.number(fallback);
    }
    let maximum = c.number(crate::modules::util_shared_vm::MAX_SAFE_INTEGER);
    crate::modules::util_shared_vm::validate_integer(
        c,
        value,
        &format!("options.{name}"),
        MIN_WATER_MARK,
        maximum,
    )
}

fn resolved(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    let promise = c.pending_promise_rooted()?;
    c.resolve_promise_rooted(promise, value)?;
    Ok(promise)
}

/// `on(emitter, event, options)`: an async iterator of the event's argument lists. Events
/// queue until read, pausing the emitter past the high water mark; an EventEmitter's
/// `error`, the signal's abort, or one of `options.close`'s events ends it.
pub(crate) fn on(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let emitter = arg(c, args, 0);
    let name = arg(c, args, 1);
    let options = arg(c, args, EMITTER_OPTIONS_ARG);
    let signal = options_signal(c, options)?;
    if signal_aborted(c, signal)? {
        let error = abort_error(c, ABORTED, AbortLayout::NameCode, Some(Cause::EnumerableReason(signal)), None)?;
        return Err(c.throw(error));
    }
    let state = on_state(c, emitter, options)?;
    let iterator = iterator_object(c, state)?;
    let handler =
        c.host_function_with_data(crate::host::shared_vm::operation!("eventsOnEvent"), state)?;
    track_listener(c, state, emitter, name, handler)?;
    track_error_and_close(c, state, emitter, name, options)?;
    if !is_nullish(c, signal) {
        attach_abort(c, state, signal)?;
    }
    Ok(iterator)
}

/// The state an `on` iteration keeps: its emitter, empty queues, flags and water marks.
fn on_state(c: &mut Context<'_>, emitter: RootId, options: RootId) -> Result<RootId, RootedError> {
    let high = water_mark(
        c,
        options,
        "highWaterMark",
        "highWatermark",
        crate::modules::util_shared_vm::MAX_SAFE_INTEGER,
    )?;
    let low = water_mark(
        c,
        options,
        "lowWaterMark",
        "lowWatermark",
        DEFAULT_LOW_WATER_MARK,
    )?;
    let state = c.null_object_rooted()?;
    put(c, state, field::EMITTER, emitter)?;
    for key in [field::EVENTS, field::WAITERS, field::LISTENERS] {
        let list = c.array_rooted(&[])?;
        put(c, state, key, list)?;
    }
    for key in [field::HAS_ERROR, field::FINISHED, field::PAUSED] {
        put_flag(c, state, key, false)?;
    }
    for (key, value) in [(field::HIGH, high), (field::LOW, low)] {
        let value = c.number(value);
        put(c, state, key, value)?;
    }
    Ok(state)
}

/// The iterator object: its `next`, `return` and `throw`, and its own `[Symbol.asyncIterator]`.
fn iterator_object(c: &mut Context<'_>, state: RootId) -> Result<RootId, RootedError> {
    let iterator = c.object_rooted()?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let key = get(c, symbol, "asyncIterator")?;
    let members = [
        Member::Method(Method::named(
            "next",
            crate::host::shared_vm::marked_operation!("eventsOnNext"),
            MethodData::Capture(0),
        )),
        Member::Method(Method::named(
            "return",
            crate::host::shared_vm::marked_operation!("eventsOnReturn"),
            MethodData::Capture(0),
        )),
        Member::Method(Method::named(
            "throw",
            crate::host::shared_vm::marked_operation!("eventsOnThrow"),
            MethodData::Capture(0),
        )),
        Member::Method(
            Method::keyed(
                Key::Rooted(key),
                crate::host::shared_vm::marked_operation!("timersIntervalIterator"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("[Symbol.asyncIterator]")),
        ),
    ];
    install_members(c, iterator, &members, Attrs::ENUMERABLE, &[state])?;
    Ok(iterator)
}

/// The EventEmitter's `error` (unless `name` is `error` itself) and the `close` events of
/// `options.close`, each of which ends the iteration.
fn track_error_and_close(
    c: &mut Context<'_>,
    state: RootId,
    emitter: RootId,
    name: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    if !is_error_name(c, name)? && callable(c, emitter, "on")?.is_some() {
        let error_handler =
            c.host_function_with_data(crate::host::shared_vm::operation!("eventsOnError"), state)?;
        let event = string(c, ERROR_EVENT);
        track_listener(c, state, emitter, event, error_handler)?;
    }
    let close_events = if is_undefined(c, options) {
        options
    } else {
        get(c, options, "close")?
    };
    if !is_nullish(c, close_events) && flag(c, close_events, "length")? {
        let close =
            c.host_function_with_data(crate::host::shared_vm::operation!("eventsOnClose"), state)?;
        for event in c.array_like_values_rooted(close_events)? {
            track_listener(c, state, emitter, event, close)?;
        }
    }
    Ok(())
}

/// Ends the iteration when `signal` aborts; the abort listener's disposable and the signal are
/// kept for `close` to remove.
fn attach_abort(c: &mut Context<'_>, state: RootId, signal: RootId) -> Result<(), RootedError> {
    let abort =
        c.host_function_with_data(crate::host::shared_vm::operation!("eventsOnAbort"), state)?;
    let undefined = c.undefined();
    let disposable =
        crate::modules::events_shared_vm::add_abort_listener(c, undefined, &[signal, abort])?;
    put(c, state, field::DISPOSABLE, disposable)?;
    put(c, state, field::SIGNAL, signal)
}

/// `listenersController().addEventListener`: registers and remembers for `removeAll`.
fn track_listener(
    c: &mut Context<'_>,
    state: RootId,
    emitter: RootId,
    name: RootId,
    handler: RootId,
) -> Result<(), RootedError> {
    add_listener(c, emitter, name, handler, false)?;
    let entry = c.array_rooted(&[emitter, name, handler])?;
    let listeners = get(c, state, field::LISTENERS)?;
    let push = get(c, listeners, "push")?;
    c.call_rooted(push, listeners, &[entry])?;
    Ok(())
}

fn shift(c: &mut Context<'_>, state: RootId, list: &str) -> Result<Option<RootId>, RootedError> {
    let list = get(c, state, list)?;
    let length = get(c, list, "length")?;
    if c.to_number(length)? == 0.0 {
        return Ok(None);
    }
    let shift = get(c, list, "shift")?;
    c.call_rooted(shift, list, &[]).map(Some)
}

fn push(c: &mut Context<'_>, state: RootId, list: &str, value: RootId) -> Result<f64, RootedError> {
    let list = get(c, state, list)?;
    let push = get(c, list, "push")?;
    let length = c.call_rooted(push, list, &[value])?;
    c.to_number(length)
}

fn length(c: &mut Context<'_>, state: RootId, list: &str) -> Result<f64, RootedError> {
    let list = get(c, state, list)?;
    let length = get(c, list, "length")?;
    c.to_number(length)
}

fn number(c: &mut Context<'_>, state: RootId, name: &str) -> Result<f64, RootedError> {
    let value = get(c, state, name)?;
    c.to_number(value)
}

/// `next()`: a queued event, then a pending error, then completion, else a wait.
pub(crate) fn on_next(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    if let Some(value) = shift(c, state, field::EVENTS)? {
        if flag(c, state, field::PAUSED)?
            && length(c, state, field::EVENTS)? < number(c, state, field::LOW)?
        {
            let emitter = get(c, state, field::EMITTER)?;
            let resume = get(c, emitter, "resume")?;
            c.call_rooted(resume, emitter, &[])?;
            put_flag(c, state, field::PAUSED, false)?;
        }
        let result = iterator_result(c, value, false)?;
        return resolved(c, result);
    }
    if flag(c, state, field::HAS_ERROR)? {
        put_flag(c, state, field::HAS_ERROR, false)?;
        let error = get(c, state, field::ERROR)?;
        let promise = c.pending_promise_rooted()?;
        c.reject_promise_rooted(promise, error)?;
        return Ok(promise);
    }
    if flag(c, state, field::FINISHED)? {
        return close(c, state);
    }
    let promise = c.pending_promise_rooted()?;
    push(c, state, field::WAITERS, promise)?;
    Ok(promise)
}

pub(crate) fn on_return(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    close(c, state)
}

/// `throw(error)`: ends the iterator with `error`, which must be an Error.
pub(crate) fn on_throw(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let error = arg(c, args, 0);
    let global = c.global_root()?;
    let error_class = get(c, global, "Error")?;
    if !c.truthy_rooted(error)? || !c.instance_of_rooted(error, error_class)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            error,
            "EventEmitter.AsyncIterator",
            "Error",
        )?);
    }
    fail(c, state, error)?;
    Ok(c.undefined())
}

/// The event's listener: its arguments go to a waiting `next()` or the queue.
pub(crate) fn on_event(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let value = c.array_rooted(args)?;
    match shift(c, state, field::WAITERS)? {
        Some(waiter) => {
            let result = iterator_result(c, value, false)?;
            c.resolve_promise_rooted(waiter, result)?;
        }
        None => {
            let size = push(c, state, field::EVENTS, value)?;
            if !flag(c, state, field::PAUSED)? && size > number(c, state, field::HIGH)? {
                put_flag(c, state, field::PAUSED, true)?;
                let emitter = get(c, state, field::EMITTER)?;
                let pause = get(c, emitter, "pause")?;
                c.call_rooted(pause, emitter, &[])?;
            }
        }
    }
    Ok(c.undefined())
}

pub(crate) fn on_error(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let error = arg(c, args, 0);
    fail(c, state, error)?;
    Ok(c.undefined())
}

pub(crate) fn on_abort(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let signal = get(c, state, field::SIGNAL)?;
    let error = abort_error(c, ABORTED, AbortLayout::NameCode, Some(Cause::EnumerableReason(signal)), None)?;
    fail(c, state, error)?;
    Ok(c.undefined())
}

pub(crate) fn on_close(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    close(c, state)
}

/// `errorHandler`: a waiting `next()` rejects, else the error waits for one; then `close`.
fn fail(c: &mut Context<'_>, state: RootId, error: RootId) -> Result<(), RootedError> {
    match shift(c, state, field::WAITERS)? {
        Some(waiter) => c.reject_promise_rooted(waiter, error)?,
        None => {
            put(c, state, field::ERROR, error)?;
            put_flag(c, state, field::HAS_ERROR, true)?;
        }
    }
    close(c, state)?;
    Ok(())
}

/// `closeHandler`: the abort listener and every listener go, waiting `next()`s complete.
fn close(c: &mut Context<'_>, state: RootId) -> Result<RootId, RootedError> {
    let disposable = get(c, state, field::DISPOSABLE)?;
    if !is_undefined(c, disposable) {
        let data = api(c)?;
        let key = get(c, data, "disposeKey")?;
        let dispose = c.get_property_rooted(disposable, key)?;
        c.call_rooted(dispose, disposable, &[])?;
        let undefined = c.undefined();
        put(c, state, field::DISPOSABLE, undefined)?;
    }
    let listeners = get(c, state, field::LISTENERS)?;
    for entry in c.array_like_values_rooted(listeners)? {
        let parts = c.array_like_values_rooted(entry)?;
        if let [emitter, name, handler] = parts[..] {
            remove_listener(c, emitter, name, handler)?;
        }
    }
    let empty = c.array_rooted(&[])?;
    put(c, state, field::LISTENERS, empty)?;
    put_flag(c, state, field::FINISHED, true)?;
    let undefined = c.undefined();
    while let Some(waiter) = shift(c, state, field::WAITERS)? {
        let done = iterator_result(c, undefined, true)?;
        c.resolve_promise_rooted(waiter, done)?;
    }
    let done = iterator_result(c, undefined, true)?;
    resolved(c, done)
}
