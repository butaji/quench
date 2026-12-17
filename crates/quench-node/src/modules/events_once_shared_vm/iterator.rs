//! `events.on`'s async iterator: a pull queue of event argument lists, fed by the event's
//! listener, and the error, abort and close paths that end the iteration.
use super::*;
use crate::host::shared_vm::{marked_operation, operation};
use crate::modules::event_target_shared_vm::{
    install_members, plain_method_keyed, Attrs, FunctionName, Key, Member, Method, MethodData,
};
use crate::modules::node_errors_shared_vm::{
    abort_error, ensure_built, AbortLayout, Cause, ABORTED,
};
use crate::modules::pull_queue::{field as queue_field, Flow, PullQueue};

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

/// `on(emitter, event, options)`: an async iterator of the event's argument lists. Events
/// queue until read, pausing the emitter past the high water mark; an EventEmitter's
/// `error`, the signal's abort, or one of `options.close`'s events ends it.
pub(crate) fn on(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let emitter = arg(c, args, 0);
    let name = arg(c, args, 1);
    let options = arg(c, args, EMITTER_OPTIONS_ARG);
    let signal = options_signal(c, options)?;
    if signal_aborted(c, signal)? {
        let error = abort_error(
            c,
            ABORTED,
            AbortLayout::NameCode,
            Some(Cause::EnumerableReason(signal)),
            None,
        )?;
        return Err(c.throw(error));
    }
    let queue = on_queue(c, emitter, options)?;
    let iterator = iterator_object(c, queue.state)?;
    let handler = c.host_function_with_data(operation!("eventsOnEvent"), queue.state)?;
    queue.listen(c, name, handler)?;
    track_error_and_close(c, queue, emitter, name, options)?;
    if !is_nullish(c, signal) {
        attach_abort(c, queue.state, signal)?;
    }
    Ok(iterator)
}

/// The queue an `on` iteration keeps: its emitter, flags and water marks.
fn on_queue(
    c: &mut Context<'_>,
    emitter: RootId,
    options: RootId,
) -> Result<PullQueue, RootedError> {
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
    PullQueue::new(c, emitter, Flow::Flag, high, low)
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
            marked_operation!("eventsOnNext"),
            MethodData::Capture(0),
        )),
        Member::Method(Method::named(
            "return",
            marked_operation!("eventsOnReturn"),
            MethodData::Capture(0),
        )),
        Member::Method(Method::named(
            "throw",
            marked_operation!("eventsOnThrow"),
            MethodData::Capture(0),
        )),
        plain_method_keyed(
            Key::Rooted(key),
            marked_operation!("timersIntervalIterator"),
            FunctionName::Exact("[Symbol.asyncIterator]"),
        ),
    ];
    install_members(c, iterator, &members, Attrs::ENUMERABLE, &[state])?;
    Ok(iterator)
}

/// The EventEmitter's `error` (unless `name` is `error` itself) and the `close` events of
/// `options.close`, each of which ends the iteration.
fn track_error_and_close(
    c: &mut Context<'_>,
    queue: PullQueue,
    emitter: RootId,
    name: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    if !is_error_name(c, name)? && callable(c, emitter, "on")?.is_some() {
        let error_handler = c.host_function_with_data(operation!("eventsOnError"), queue.state)?;
        let event = string(c, ERROR_EVENT);
        queue.listen(c, event, error_handler)?;
    }
    let close_events = if is_undefined(c, options) {
        options
    } else {
        get(c, options, "close")?
    };
    if !is_nullish(c, close_events) && flag(c, close_events, "length")? {
        let close = c.host_function_with_data(operation!("eventsOnClose"), queue.state)?;
        for event in c.array_like_values_rooted(close_events)? {
            queue.listen(c, event, close)?;
        }
    }
    Ok(())
}

/// Ends the iteration when `signal` aborts; the abort listener's disposable and the signal are
/// kept for `close` to remove.
fn attach_abort(c: &mut Context<'_>, state: RootId, signal: RootId) -> Result<(), RootedError> {
    let abort = c.host_function_with_data(operation!("eventsOnAbort"), state)?;
    let undefined = c.undefined();
    let disposable =
        crate::modules::events_shared_vm::add_abort_listener(c, undefined, &[signal, abort])?;
    put(c, state, queue_field::DISPOSABLE, disposable)?;
    put(c, state, field::SIGNAL, signal)
}

/// The queue of the running `on` iteration's handler.
fn state_queue(c: &mut Context<'_>) -> Result<PullQueue, RootedError> {
    Ok(PullQueue::at(c.host_function_data()?, Flow::Flag))
}

/// `next()`.
pub(crate) fn on_next(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    state_queue(c)?.next(c)
}

pub(crate) fn on_return(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    state_queue(c)?.close(c)
}

/// `throw(error)`: ends the iterator with `error`, which must be an Error.
pub(crate) fn on_throw(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let error = arg(c, args, 0);
    let global = c.global_root()?;
    let error_class = get(c, global, "Error")?;
    ensure_built(
        !(!c.truthy_rooted(error)? || !c.instance_of_rooted(error, error_class)?),
        || {
            crate::modules::util_shared_vm::argument_type_error(
                c,
                error,
                "EventEmitter.AsyncIterator",
                "Error",
            )
        },
    )?;
    state_queue(c)?.fail(c, error)?;
    Ok(c.undefined())
}

/// The event's listener: its arguments go to a waiting `next()` or the queue.
pub(crate) fn on_event(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = c.array_rooted(args)?;
    state_queue(c)?.push(c, value)?;
    Ok(c.undefined())
}

pub(crate) fn on_error(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let error = arg(c, args, 0);
    state_queue(c)?.fail(c, error)?;
    Ok(c.undefined())
}

pub(crate) fn on_abort(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let signal = get(c, state, field::SIGNAL)?;
    let error = abort_error(
        c,
        ABORTED,
        AbortLayout::NameCode,
        Some(Cause::EnumerableReason(signal)),
        None,
    )?;
    state_queue(c)?.fail(c, error)?;
    Ok(c.undefined())
}

pub(crate) fn on_close(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    state_queue(c)?.close(c)
}
