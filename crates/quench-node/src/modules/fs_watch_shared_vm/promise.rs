//! Promise consumers own a private FIFO; the shared event handle owns kernel work.
mod options;
mod queue;

use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::host_members::define_data;
use crate::modules::js::{get, is_nullish, node_state, THIRD_ARGUMENT};
use crate::modules::node_errors_shared_vm::{abort_error, AbortLayout, Cause, ABORTED};
use crate::modules::node_errors_shared_vm::{plain_coded, ErrorClass};
use options::{saved_options, validate_saved_options};
use quench_runtime::{NativeContext, RootId, RootedError};
use queue::{clear_queue, is_closed, queue_length, result, settle, signal};

/// The captured-value slots of a promise consumer's record: its queue, options and matcher.
const QUEUE_SLOT: usize = 0;
const OPTIONS_SLOT: usize = 1;
const MATCHER_SLOT: usize = 2;
fn api(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    super::sub_api(context, "promise")
}
fn call(
    context: &mut NativeContext<'_>,
    name: &str,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    super::call_sub_api(context, "promise", name, receiver, args)
}
/// `AbortError.prototype`, the prototype an abort error from the promise API takes.
pub(super) fn abort_prototype(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let api = api(context)?;
    let constructor = get(context, api, "AbortError")?;
    get(context, constructor, "prototype")
}
pub(super) fn create(
    context: &mut NativeContext<'_>,
    filename: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let (_, filename) = super::path_argument(context, filename, "path")?;
    let saved = saved_options(context, options)?;
    validate_saved_options(context, saved)?;
    let signal = get(context, saved, "signal")?;
    crate::modules::util_shared_vm::validate_abort_signal(context, signal, "options.signal")?;
    let ignore = get(context, saved, "ignore")?;
    let matcher = super::ignore_matcher(context, ignore)?;
    let encoding = get(context, saved, "encoding")?;
    let encoding = super::watch_encoding(context, encoding)?;
    reject_if_aborted(context, signal)?;
    let data = watch_data(context, saved, matcher)?;
    let callback = context.host_function_with_data(operation!("fsPromiseWatchEvent"), data)?;
    let persistent = get(context, saved, "persistent")?;
    let persistent = context.truthy_rooted(persistent)?;
    let handle = super::raw_watch(context, filename, persistent, encoding, callback)?;
    define_data(
        context,
        data,
        &[(Key::Name("handle"), handle)],
        Attrs::ENUMERABLE,
    )?;
    if !is_nullish(context, signal) {
        cancel_on_abort(context, signal, data)?;
    }
    let undefined = context.undefined();
    call(context, "makeIterator", undefined, &[data])
}

/// An already-aborted signal rejects the watch before anything starts.
fn reject_if_aborted(context: &mut NativeContext<'_>, signal: RootId) -> Result<(), RootedError> {
    if is_nullish(context, signal) {
        return Ok(());
    }
    let aborted = get(context, signal, "aborted")?;
    if context.truthy_rooted(aborted)? {
        let prototype = abort_prototype(context)?;
        let error = abort_error(
            context,
            ABORTED,
            AbortLayout::CauseFirst,
            Some(Cause::Reason(signal)),
            Some(prototype),
        )?;
        return Err(context.throw(error));
    }
    Ok(())
}

/// The shared record a promise consumer drains: its queue, options and matcher.
fn watch_data(
    context: &mut NativeContext<'_>,
    saved: RootId,
    matcher: RootId,
) -> Result<RootId, RootedError> {
    let data = context.object_rooted()?;
    let queue = context.array_rooted(&[])?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("queue"), DataValue::Capture(QUEUE_SLOT)),
            Member::Data(Key::Name("options"), DataValue::Capture(OPTIONS_SLOT)),
            Member::Data(Key::Name("matcher"), DataValue::Capture(MATCHER_SLOT)),
        ],
        Attrs::ENUMERABLE,
        &[queue, saved, matcher],
    )?;
    let phase = context.string_rooted("watching");
    define_data(
        context,
        data,
        &[(Key::Name("phase"), phase)],
        Attrs::ENUMERABLE,
    )?;
    Ok(data)
}

/// Aborting the signal cancels the watch through its `cancel` callback.
fn cancel_on_abort(
    context: &mut NativeContext<'_>,
    signal: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let cancel = context.host_function_with_data(operation!("fsPromiseWatchCancel"), data)?;
    define_data(
        context,
        data,
        &[(Key::Name("cancel"), cancel)],
        Attrs::ENUMERABLE,
    )?;
    let add = get(context, signal, "addEventListener")?;
    let event = context.string_rooted("abort");
    let shared = node_state(context);
    let events = shared
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("event API missing"))?;
    let once = get(context, events, "abortListenerOptions")?;
    context.call_rooted(add, signal, &[event, cancel, once])?;
    Ok(())
}
pub(crate) fn next(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = args.first().copied().unwrap_or_else(|| context.undefined());
    let executor = context.host_function_with_data(operation!("fsPromiseWatchExecutor"), data)?;
    let api = api(context)?;
    let promise = get(context, api, "PromiseConstructor")?;
    context.construct_rooted(promise, promise, &[executor])
}
pub(crate) fn executor(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let pending = context.object_rooted()?;
    let resolve = args.first().copied().unwrap_or_else(|| context.undefined());
    let reject = args.get(1).copied().unwrap_or_else(|| context.undefined());
    install_members(
        context,
        pending,
        &[
            Member::Data(Key::Name("resolve"), DataValue::Capture(0)),
            Member::Data(Key::Name("reject"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[resolve, reject],
    )?;
    define_data(
        context,
        data,
        &[(Key::Name("pending"), pending)],
        Attrs::ENUMERABLE,
    )?;
    settle(context, data)?;
    Ok(context.undefined())
}
pub(crate) fn event(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let kind = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let filename = args
        .get(THIRD_ARGUMENT)
        .copied()
        .unwrap_or_else(|| context.undefined());
    let matcher = get(context, data, "matcher")?;
    if is_ignored(context, matcher, filename)? {
        return Ok(context.undefined());
    }
    let queue = get(context, data, "queue")?;
    let options = get(context, data, "options")?;
    let capacity = queue_capacity(context, options)?;
    let record = context.object_rooted()?;
    if queue_length(context, queue)? < capacity {
        enqueue_event(context, data, queue, record, kind, filename)?;
    } else {
        overflow(context, data, queue, options, record, capacity)?;
    }
    Ok(context.undefined())
}

/// Queues an event (its type and filename) as a record and settles a waiting consumer with it.
fn enqueue_event(
    context: &mut NativeContext<'_>,
    data: RootId,
    queue: RootId,
    record: RootId,
    kind: RootId,
    filename: RootId,
) -> Result<(), RootedError> {
    let value = context.null_object_rooted()?;
    install_members(
        context,
        value,
        &[
            Member::Data(Key::Name("eventType"), DataValue::Capture(0)),
            Member::Data(Key::Name("filename"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[kind, filename],
    )?;
    define_data(
        context,
        record,
        &[(Key::Name("value"), value)],
        Attrs::ENUMERABLE,
    )?;
    call(context, "push", queue, &[record])?;
    settle(context, data)
}

/// Whether the watch's `ignore` matcher drops `filename` (a nullish name or matcher never does).
fn is_ignored(
    context: &mut NativeContext<'_>,
    matcher: RootId,
    filename: RootId,
) -> Result<bool, RootedError> {
    if is_nullish(context, filename) || is_nullish(context, matcher) {
        return Ok(false);
    }
    let undefined = context.undefined();
    let ignored = context.call_rooted(matcher, undefined, &[filename])?;
    context.truthy_rooted(ignored)
}

/// The queue limit `options.maxQueue`, which must be a number.
fn queue_capacity(context: &mut NativeContext<'_>, options: RootId) -> Result<f64, RootedError> {
    let capacity = get(context, options, "maxQueue")?;
    context
        .rooted_value(capacity)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("invalid watch queue limit"))
}

/// A full queue: under the `error` overflow policy the queue is cleared and a coded error is
/// queued; any other policy warns through `process.emitWarning`.
fn overflow(
    context: &mut NativeContext<'_>,
    data: RootId,
    queue: RootId,
    options: RootId,
    record: RootId,
    capacity: f64,
) -> Result<(), RootedError> {
    let overflow = get(context, options, "overflow")?;
    if context.string_text(overflow)?.as_deref() != Some("error") {
        return warn_max_queue_exceeded(context);
    }
    clear_queue(context, queue)?;
    let error = plain_coded(
        context,
        ErrorClass::Error,
        crate::modules::codes::FS_WATCH_QUEUE_OVERFLOW,
        &format!("fs.watch() queued more than {capacity} events"),
    )?;
    define_data(
        context,
        record,
        &[(Key::Name("error"), error)],
        Attrs::ENUMERABLE,
    )?;
    call(context, "push", queue, &[record])?;
    settle(context, data)
}

fn warn_max_queue_exceeded(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let emit = get(context, process, "emitWarning")?;
    let text = context.string_rooted("fs.watch maxQueue exceeded");
    context.call_rooted(emit, process, &[text])?;
    Ok(())
}

pub(crate) fn cancel(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let handle = get(context, data, "handle")?;
    super::handle_close(context, handle, &[handle])?;
    settle(context, data)?;
    Ok(context.undefined())
}
pub(crate) fn finish(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = args.first().copied().unwrap_or_else(|| context.undefined());
    if !is_closed(context, data)? {
        let phase = context.string_rooted("closed");
        define_data(
            context,
            data,
            &[(Key::Name("phase"), phase)],
            Attrs::ENUMERABLE,
        )?;
        let handle = get(context, data, "handle")?;
        super::handle_close(context, handle, &[handle])?;
        let signal = signal(context, data)?;
        if !is_nullish(context, signal) {
            let cancel = get(context, data, "cancel")?;
            let remove = get(context, signal, "removeEventListener")?;
            let event = context.string_rooted("abort");
            context.call_rooted(remove, signal, &[event, cancel])?;
        }
        let queue = get(context, data, "queue")?;
        clear_queue(context, queue)?;
        settle(context, data)?;
    }
    result(context, None)
}
