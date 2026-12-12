//! `internal/streams/end-of-stream`: `finished(stream[, options], callback)` and its
//! promise form.

use super::errors;
use super::utils::{self, is_readable_node_stream, is_writable_node_stream};
use super::{intrinsic, next_tick, on, put_bool};
use crate::modules::js::{
    Context, Outcome, THIRD_ARGUMENT, arg, closure, get, is_nullish, is_undefined, put,
};
use quench_runtime::{RootId, RootedError};

#[path = "eos/events.rs"]
mod events;
#[path = "eos/promises.rs"]
mod promises;
#[path = "eos/web.rs"]
mod web;

pub(crate) use events::{
    abort, cleanup, on_close, on_closed, on_end, on_error, on_finish, on_legacy_finish, on_request,
};
pub(crate) use promises::{
    Tolerated, dispose_settle, promises_finished, promises_finished_settle, settle_when_finished,
};
use web::eos_web;
pub(crate) use web::{web_abort, web_deliver, web_settled};

/// The listeners `eos` installs, each sharing one record.
const LISTENERS: &[(&str, crate::host::shared_vm::MarkedOperation)] = &[
    (
        "onlegacyfinish",
        crate::host::shared_vm::marked_operation!("streamEosOnLegacyFinish"),
    ),
    (
        "onfinish",
        crate::host::shared_vm::marked_operation!("streamEosOnFinish"),
    ),
    (
        "onend",
        crate::host::shared_vm::marked_operation!("streamEosOnEnd"),
    ),
    (
        "onerror",
        crate::host::shared_vm::marked_operation!("streamEosOnError"),
    ),
    (
        "onclose",
        crate::host::shared_vm::marked_operation!("streamEosOnClose"),
    ),
    (
        "onclosed",
        crate::host::shared_vm::marked_operation!("streamEosOnClosed"),
    ),
    (
        "onrequest",
        crate::host::shared_vm::marked_operation!("streamEosOnRequest"),
    ),
];

/// Arguments of `finished(stream, callback)` when the options are omitted.
const CALLBACK_WITHOUT_OPTIONS_ARITY: usize = 2;
/// `eos(stream[, options], callback)`, the exported `finished`.
pub(crate) fn finished(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, mut options, mut callback) =
        (arg(c, args, 0), arg(c, args, 1), arg(c, args, THIRD_ARGUMENT));
    if args.len() == CALLBACK_WITHOUT_OPTIONS_ARITY {
        callback = options;
        options = c.undefined();
    }
    eos(c, stream, options, callback)
}

/// `eos(stream, options, callback)`: the cleanup function it returns.
/// `eos(stream, options, callback)`: the cleanup function it returns.
pub(crate) fn eos(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
    callback: RootId,
) -> Outcome {
    let options = eos_options(c, options)?;
    if !c.is_callable_rooted(callback)? {
        return Err(super::super::util_shared_vm::argument_type_error(
            c, callback, "callback", "function",
        )?);
    }
    let signal = get(c, options, "signal")?;
    super::super::util_shared_vm::validate_abort_signal(c, signal, "options.signal")?;
    let record = new_record(c, stream, callback)?;
    if utils::is_readable_stream(c, stream)? || utils::is_writable_stream(c, stream)? {
        return eos_web(c, record, stream, signal);
    }
    ensure_node_stream(c, stream)?;
    let facts = node_facts(c, record, stream, options)?;
    attach_listeners(c, record, stream, options, &facts)?;
    settle_if_finished(c, record, stream, &facts)?;
    let cleanup = closure(
        c,
        crate::host::shared_vm::operation!("streamEosCleanup"),
        "cleanup",
        &[record],
    )?;
    if c.truthy_rooted(signal)? && !c.truthy_rooted(facts.closed)? {
        let operation = crate::host::shared_vm::operation!("streamEosAbort");
        arm_signal(c, record, signal, operation)?;
    }
    Ok(cleanup)
}

fn new_record(
    c: &mut Context<'_>,
    stream: RootId,
    callback: RootId,
) -> Result<RootId, RootedError> {
    let record = c.null_object_rooted()?;
    put(c, record, "stream", stream)?;
    put(c, record, "callback", callback)?;
    put_bool(c, record, "called", false)?;
    put_bool(c, record, "cleaned", false)?;
    Ok(record)
}

fn ensure_node_stream(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    if utils::is_node_stream(c, stream)? {
        return Ok(());
    }
    let error = errors::invalid_argument_type(
        c,
        stream,
        "stream",
        "an instance of ReadableStream, WritableStream, or Stream",
    )?;
    Err(c.throw(error))
}

/// `options` as `eos` takes them: an object, or none (an empty one).
fn eos_options(c: &mut Context<'_>, options: RootId) -> Outcome {
    if is_nullish(c, options) {
        return c.object_rooted();
    }
    if !c.is_object_rooted(options)?
        || c.is_array_rooted(options)?
        || c.is_callable_rooted(options)?
    {
        return Err(super::super::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    Ok(options)
}

/// The stream facts `eos` decides with, each read once.
struct Facts {
    readable: RootId,
    writable: RootId,
    will_emit_close: bool,
    writable_state: RootId,
    readable_state: RootId,
    writable_finished: Option<bool>,
    readable_finished: Option<bool>,
    closed: RootId,
}

/// Reads the node stream's facts into the record, which its listeners read back.
fn node_facts(
    c: &mut Context<'_>,
    record: RootId,
    stream: RootId,
    options: RootId,
) -> Result<Facts, RootedError> {
    let (readable, writable) = half_flags(c, stream, options)?;
    put(c, record, "readable", readable)?;
    put(c, record, "writable", writable)?;
    let writable_state = get(c, stream, "_writableState")?;
    let readable_state = get(c, stream, "_readableState")?;
    let will_emit_close = emits_close(c, stream, readable, writable)?;
    put_bool(c, record, "willEmitClose", will_emit_close)?;
    let writable_finished = utils::is_writable_finished(c, stream, Some(false))?;
    let value = utils::tri(c, writable_finished);
    put(c, record, "writableFinished", value)?;
    let readable_finished = utils::is_readable_finished(c, stream, Some(false))?;
    let value = utils::tri(c, readable_finished);
    put(c, record, "readableFinished", value)?;
    let closed = utils::is_closed(c, stream)?;
    put(c, record, "closed", closed)?;
    Ok(Facts {
        readable,
        writable,
        will_emit_close,
        writable_state,
        readable_state,
        writable_finished,
        readable_finished,
        closed,
    })
}

/// The `readable` and `writable` options, each defaulting to the stream's node-stream kind.
fn half_flags(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let mut readable = get(c, options, "readable")?;
    if is_nullish(c, readable) {
        let value = is_readable_node_stream(c, stream, false)?;
        readable = c.boolean(value);
    }
    let mut writable = get(c, options, "writable")?;
    if is_nullish(c, writable) {
        let value = is_writable_node_stream(c, stream)?;
        writable = c.boolean(value);
    }
    Ok((readable, writable))
}

/// Whether the stream emits `close` itself, its halves matching the `readable`/`writable` flags.
fn emits_close(
    c: &mut Context<'_>,
    stream: RootId,
    readable: RootId,
    writable: RootId,
) -> Result<bool, RootedError> {
    if utils::will_emit_close(c, stream)? != Some(true) {
        return Ok(false);
    }
    let node_readable = is_readable_node_stream(c, stream, false)?;
    let node_readable = c.boolean(node_readable);
    let node_writable = is_writable_node_stream(c, stream)?;
    let node_writable = c.boolean(node_writable);
    Ok(c.strict_equal_rooted(node_readable, readable)?
        && c.strict_equal_rooted(node_writable, writable)?)
}

/// Installs `eos`'s listeners on the stream and its request, each reading the shared record.
fn attach_listeners(
    c: &mut Context<'_>,
    record: RootId,
    stream: RootId,
    options: RootId,
    facts: &Facts,
) -> Result<(), RootedError> {
    for &(name, operation) in LISTENERS {
        let listener = closure(c, operation.id(), name, &[record])?;
        put(c, record, name, listener)?;
    }
    if utils::is_request(c, stream)? {
        attach_request_events(c, record, stream, facts.will_emit_close)?;
    } else if c.truthy_rooted(facts.writable)? && !c.truthy_rooted(facts.writable_state)? {
        let legacy = get(c, record, "onlegacyfinish")?;
        on(c, stream, "end", legacy)?;
        on(c, stream, "close", legacy)?;
    }
    let aborted = get(c, stream, "aborted")?;
    if !facts.will_emit_close
        && c.rooted_value(aborted)
            .is_some_and(|value| value.as_bool().is_some())
    {
        let onclose = get(c, record, "onclose")?;
        on(c, stream, "aborted", onclose)?;
    }
    let onend = get(c, record, "onend")?;
    on(c, stream, "end", onend)?;
    let onfinish = get(c, record, "onfinish")?;
    on(c, stream, "finish", onfinish)?;
    let error_option = get(c, options, "error")?;
    let no = c.boolean(false);
    if !c.strict_equal_rooted(error_option, no)? {
        let onerror = get(c, record, "onerror")?;
        on(c, stream, "error", onerror)?;
    }
    let onclose = get(c, record, "onclose")?;
    on(c, stream, "close", onclose)
}

/// A request's `finish`, `abort` and `request` listeners, and `onrequest` when it already has one.
fn attach_request_events(
    c: &mut Context<'_>,
    record: RootId,
    stream: RootId,
    will_emit_close: bool,
) -> Result<(), RootedError> {
    let onfinish = get(c, record, "onfinish")?;
    on(c, stream, "complete", onfinish)?;
    if !will_emit_close {
        let onclose = get(c, record, "onclose")?;
        on(c, stream, "abort", onclose)?;
    }
    let request = get(c, stream, "req")?;
    let onrequest = get(c, record, "onrequest")?;
    if c.truthy_rooted(request)? {
        let undefined = c.undefined();
        c.call_rooted(onrequest, undefined, &[])?;
    } else {
        on(c, stream, "request", onrequest)?;
    }
    Ok(())
}

/// Schedules the callback's settlement now when the stream has already closed or finished.
fn settle_if_finished(
    c: &mut Context<'_>,
    record: RootId,
    stream: RootId,
    facts: &Facts,
) -> Result<(), RootedError> {
    if let Some(name) = settlement(c, stream, facts)? {
        let settle = get(c, record, name)?;
        next_tick(c, settle, &[])?;
    }
    Ok(())
}

/// The listener that settles now: `onclose` once closed, `onclosed` once finished.
fn settlement(
    c: &mut Context<'_>,
    stream: RootId,
    facts: &Facts,
) -> Result<Option<&'static str>, RootedError> {
    if c.truthy_rooted(facts.closed)? {
        return Ok(Some("onclose"));
    }
    if error_emitted(c, facts.writable_state)? || error_emitted(c, facts.readable_state)? {
        return Ok((!facts.will_emit_close).then_some("onclosed"));
    }
    let finished = writable_half_done(c, stream, facts)?
        || readable_half_done(c, stream, facts)?
        || request_ended(c, stream, facts)?;
    Ok(finished.then_some("onclosed"))
}

/// Whether a state's `errorEmitted` is set; a missing state has none.
fn error_emitted(c: &mut Context<'_>, state: RootId) -> Result<bool, RootedError> {
    if !c.truthy_rooted(state)? {
        return Ok(false);
    }
    let emitted = get(c, state, "errorEmitted")?;
    c.truthy_rooted(emitted)
}

/// Whether the writable half alone is finished (its readable half absent or finished).
fn writable_half_done(
    c: &mut Context<'_>,
    stream: RootId,
    facts: &Facts,
) -> Result<bool, RootedError> {
    let readable_flag = c.truthy_rooted(facts.readable)?;
    Ok(!readable_flag
        && (!facts.will_emit_close || utils::is_readable(c, stream)?.is_some_and(|value| value))
        && (facts.writable_finished == Some(true) || utils::is_writable(c, stream)? == Some(false))
        && no_pending_callbacks(c, facts.writable_state)?)
}

/// Whether the readable half alone is finished (its writable half absent or finished).
fn readable_half_done(
    c: &mut Context<'_>,
    stream: RootId,
    facts: &Facts,
) -> Result<bool, RootedError> {
    let writable_flag = c.truthy_rooted(facts.writable)?;
    Ok(!writable_flag
        && (!facts.will_emit_close || utils::is_writable(c, stream)?.is_some_and(|value| value))
        && (facts.readable_finished == Some(true) || utils::is_readable(c, stream)? == Some(false)))
}

/// Whether a readable state read and a request both ended, by abort.
fn request_ended(c: &mut Context<'_>, stream: RootId, facts: &Facts) -> Result<bool, RootedError> {
    let request = get(c, stream, "req")?;
    let aborted = get(c, stream, "aborted")?;
    Ok(c.truthy_rooted(facts.readable_state)?
        && c.truthy_rooted(request)?
        && c.truthy_rooted(aborted)?)
}

/// Aborts the disposal when `signal` aborts, or now when it already has, else keeps the abort
/// listener's disposable on `record`.
fn arm_signal(
    c: &mut Context<'_>,
    record: RootId,
    signal: RootId,
    operation: quench_runtime::HostFunctionId,
) -> Result<(), RootedError> {
    let abort = closure(c, operation, "abort", &[record, signal])?;
    let aborted = get(c, signal, "aborted")?;
    if c.truthy_rooted(aborted)? {
        next_tick(c, abort, &[])?;
    } else {
        let disposable = utils::add_abort_listener(c, signal, abort)?;
        put(c, record, "disposable", disposable)?;
    }
    Ok(())
}

/// `wState == null || wState.pendingcb === undefined || wState.pendingcb === 0`.
fn no_pending_callbacks(c: &mut Context<'_>, state: RootId) -> Result<bool, RootedError> {
    if is_nullish(c, state) {
        return Ok(true);
    }
    let pending = get(c, state, "pendingcb")?;
    Ok(is_undefined(c, pending)
        || c.rooted_value(pending).and_then(|value| value.as_number()) == Some(0.0))
}

/// The user's callback, called once with `this` the stream: no longer after `cleanup`
/// unless `even_cleaned` (the abort path calls the callback it held before cleaning up).
fn invoke(
    c: &mut Context<'_>,
    record: RootId,
    args: &[RootId],
    even_cleaned: bool,
) -> Result<(), RootedError> {
    if super::truthy_member(c, record, "called")?
        || (!even_cleaned && super::truthy_member(c, record, "cleaned")?)
    {
        return Ok(());
    }
    put_bool(c, record, "called", true)?;
    let disposable = get(c, record, "disposable")?;
    if !is_nullish(c, disposable) {
        let key = intrinsic(c, |i| i.slot(super::Slot::Dispose))?;
        let dispose = c.get_property_rooted(disposable, key)?;
        c.call_rooted(dispose, disposable, &[])?;
    }
    let stream = get(c, record, "stream")?;
    let callback = get(c, record, "callback")?;
    c.call_rooted(callback, stream, args)?;
    Ok(())
}

/// `eos(stream, options, callback)` from Rust with an options record.
pub(crate) fn eos_with(
    c: &mut Context<'_>,
    stream: RootId,
    readable: Option<bool>,
    writable: Option<bool>,
    callback: RootId,
) -> Outcome {
    let options = c.object_rooted()?;
    for (name, value) in [("readable", readable), ("writable", writable)] {
        let value = match value {
            Some(value) => c.boolean(value),
            None => c.undefined(),
        };
        put(c, options, name, value)?;
    }
    eos(c, stream, options, callback)
}

/// Calls `cleanup` (an `eos` cleanup function).
pub(crate) fn run_cleanup(c: &mut Context<'_>, cleanup: RootId) -> Result<(), RootedError> {
    let undefined = c.undefined();
    c.call_rooted(cleanup, undefined, &[]).map(drop)
}
