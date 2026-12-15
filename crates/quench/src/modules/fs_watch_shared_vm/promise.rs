//! Promise consumers own a private FIFO; the shared event handle owns kernel work.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{THIRD_ARGUMENT, get, is_nullish, node_state};
use crate::modules::node_errors_shared_vm::{Plain, plain_coded};
use quench_runtime::{NativeContext, RootId, RootedError};

const DEFAULT_MAX_QUEUE: f64 = 2048.0;
use crate::modules::util_shared_vm::MAX_SAFE_INTEGER;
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
pub(super) fn abort_error(
    context: &mut NativeContext<'_>,
    signal: RootId,
) -> Result<RootId, RootedError> {
    let error = context.error_rooted("The operation was aborted")?;
    let api = api(context)?;
    let constructor = get(context, api, "AbortError")?;
    let prototype = get(context, constructor, "prototype")?;
    context.set_prototype_rooted(error, prototype)?;
    let cause = get(context, signal, "reason")?;
    let key = context.string_rooted("cause");
    install_members(
        context,
        error,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[cause],
    )?;
    let code = context.string_rooted("ABORT_ERR");
    let name = context.string_rooted("AbortError");
    install_members(
        context,
        error,
        &[
            Member::Data(Key::Name("code"), DataValue::Capture(0)),
            Member::Data(Key::Name("name"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[code, name],
    )?;
    Ok(error)
}
/// The range rule a `maxQueue` value violates, when it does.
fn max_queue_rule(number: f64) -> Option<String> {
    if !number.is_finite() || number.fract() != 0.0 {
        Some("an integer".to_owned())
    } else if number.abs() > MAX_SAFE_INTEGER {
        Some(format!(">= -{MAX_SAFE_INTEGER} && <= {MAX_SAFE_INTEGER}"))
    } else {
        None
    }
}
fn max_queue(context: &mut NativeContext<'_>, value: RootId) -> Result<(), RootedError> {
    let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    else {
        let error = crate::modules::util_shared_vm::argument_type_error(
            context,
            value,
            "options.maxQueue",
            "number",
        )?;
        return Err(crate::modules::net_options_shared_vm::validator_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    };
    if let Some(rule) = max_queue_rule(number) {
        let received = crate::modules::util_shared_vm::range_error_received(context, value)?;
        let message = format!("The value of \"options.maxQueue\" is out of range. It must be {rule}. Received {received}");
        return Err(crate::modules::util_shared_vm::out_of_range_message(context, &message, crate::modules::util_shared_vm::Decoration::Hidden));
    }
    Ok(())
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
    let callback = context.host_function_with_data(
        crate::host::shared_vm::operation!("fsPromiseWatchEvent"),
        data,
    )?;
    let persistent = get(context, saved, "persistent")?;
    let persistent = context.truthy_rooted(persistent)?;
    let handle = super::raw_watch(context, filename, persistent, encoding, callback)?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("handle"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[handle],
    )?;
    if !is_nullish(context, signal) {
        cancel_on_abort(context, signal, data)?;
    }
    let undefined = context.undefined();
    call(context, "makeIterator", undefined, &[data])
}

/// A copy of the options with every watch default filled in.
fn saved_options(context: &mut NativeContext<'_>, options: RootId) -> Result<RootId, RootedError> {
    let saved = context.object_rooted()?;
    for name in [
        "persistent",
        "recursive",
        "encoding",
        "maxQueue",
        "overflow",
        "signal",
        "ignore",
    ] {
        let mut value = get(context, options, name)?;
        if context
            .rooted_value(value)
            .is_some_and(|value| value.is_undefined())
        {
            value = match name {
                "persistent" => context.boolean(true),
                "recursive" => context.boolean(false),
                "encoding" => context.string_rooted("utf8"),
                "maxQueue" => context.number(DEFAULT_MAX_QUEUE),
                "overflow" => context.string_rooted("ignore"),
                _ => value,
            };
        }
        {
            let member_key = context.string_rooted(name);
            install_members(context, saved, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[value])?;
        }
    }
    Ok(saved)
}

fn validate_saved_options(
    context: &mut NativeContext<'_>,
    saved: RootId,
) -> Result<(), RootedError> {
    for name in ["persistent", "recursive"] {
        let value = get(context, saved, name)?;
        super::boolean_option(context, value, &format!("options.{name}"), false)?;
    }
    let capacity = get(context, saved, "maxQueue")?;
    max_queue(context, capacity)?;
    let overflow = get(context, saved, "overflow")?;
    let overflow_text = context.string_text(overflow)?;
    if !matches!(overflow_text.as_deref(), Some("ignore" | "error")) {
        let inspect = crate::modules::util_shared_vm::internal_inspect(context)?;
        let undefined = context.undefined();
        let detail = context.call_rooted(inspect, undefined, &[overflow])?;
        let detail = context.to_string(detail)?;
        let error = context.type_error_rooted(&format!(
            "The property 'options.overflow' must be one of: 'ignore', 'error'. Received {detail}"
        ))?;
        crate::modules::node_errors_shared_vm::decorate_type_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_VALUE,
        )?;
        crate::modules::node_errors_shared_vm::hide_type_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_VALUE,
        )?;
        return Err(context.throw(error));
    }
    Ok(())
}

/// An already-aborted signal rejects the watch before anything starts.
fn reject_if_aborted(context: &mut NativeContext<'_>, signal: RootId) -> Result<(), RootedError> {
    if is_nullish(context, signal) {
        return Ok(());
    }
    let aborted = get(context, signal, "aborted")?;
    if context.truthy_rooted(aborted)? {
        let error = abort_error(context, signal)?;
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
            Member::Data(Key::Name("queue"), DataValue::Capture(0)),
            Member::Data(Key::Name("options"), DataValue::Capture(1)),
            Member::Data(Key::Name("matcher"), DataValue::Capture(2)),
        ],
        Attrs::ENUMERABLE,
        &[queue, saved, matcher],
    )?;
    let phase = context.string_rooted("watching");
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("phase"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[phase],
    )?;
    Ok(data)
}

/// Aborting the signal cancels the watch through its `cancel` callback.
fn cancel_on_abort(
    context: &mut NativeContext<'_>,
    signal: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let cancel = context.host_function_with_data(
        crate::host::shared_vm::operation!("fsPromiseWatchCancel"),
        data,
    )?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("cancel"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[cancel],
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
fn queue_length(context: &mut NativeContext<'_>, queue: RootId) -> Result<f64, RootedError> {
    let length = get(context, queue, "length")?;
    context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("watch queue has invalid length"))
}
fn clear_queue(context: &mut NativeContext<'_>, queue: RootId) -> Result<(), RootedError> {
    let key = context.string_rooted("length");
    let zero = context.number(0.0);
    context.set_property_rooted(queue, key, zero, queue)?;
    Ok(())
}
fn result(context: &mut NativeContext<'_>, item: Option<RootId>) -> Result<RootId, RootedError> {
    let result = context.null_object_rooted()?;
    if let Some(item) = item {
        install_members(
            context,
            result,
            &[
                Member::Data(Key::Name("value"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[item],
        )?;
    }
    let done = context.boolean(item.is_none());
    install_members(
        context,
        result,
        &[
            Member::Data(Key::Name("done"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[done],
    )?;
    Ok(result)
}
fn take(
    context: &mut NativeContext<'_>,
    data: RootId,
) -> Result<Option<(bool, RootId)>, RootedError> {
    let queue = get(context, data, "queue")?;
    if queue_length(context, queue)? == 0.0 {
        return Ok(None);
    }
    let record = call(context, "shift", queue, &[])?;
    let error = get(context, record, "error")?;
    if !is_nullish(context, error) {
        Ok(Some((true, error)))
    } else {
        let value = get(context, record, "value")?;
        Ok(Some((false, result(context, Some(value))?)))
    }
}
fn signal(context: &mut NativeContext<'_>, data: RootId) -> Result<RootId, RootedError> {
    let options = get(context, data, "options")?;
    get(context, options, "signal")
}
fn is_closed(context: &mut NativeContext<'_>, data: RootId) -> Result<bool, RootedError> {
    let phase = get(context, data, "phase")?;
    Ok(context.string_text(phase)?.as_deref() == Some("closed"))
}
fn settle(context: &mut NativeContext<'_>, data: RootId) -> Result<(), RootedError> {
    let pending = get(context, data, "pending")?;
    if is_nullish(context, pending) {
        return Ok(());
    }
    let outcome = if let Some(item) = take(context, data)? {
        Some(item)
    } else if is_closed(context, data)? {
        Some((false, result(context, None)?))
    } else {
        let signal = signal(context, data)?;
        if !is_nullish(context, signal) {
            let aborted = get(context, signal, "aborted")?;
            if context.truthy_rooted(aborted)? {
                Some((true, abort_error(context, signal)?))
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some((rejected, value)) = outcome {
        let function = get(
            context,
            pending,
            if rejected { "reject" } else { "resolve" },
        )?;
        let null = context.null();
        install_members(
            context,
            data,
            &[
                Member::Data(Key::Name("pending"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[null],
        )?;
        if rejected {
            let undefined = context.undefined();
            finish(context, undefined, &[data])?;
        }
        let undefined = context.undefined();
        context.call_rooted(function, undefined, &[value])?;
    }
    Ok(())
}
pub(crate) fn next(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = args.first().copied().unwrap_or_else(|| context.undefined());
    let executor = context.host_function_with_data(
        crate::host::shared_vm::operation!("fsPromiseWatchExecutor"),
        data,
    )?;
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
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("pending"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[pending],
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
    let filename = args.get(THIRD_ARGUMENT).copied().unwrap_or_else(|| context.undefined());
    let matcher = get(context, data, "matcher")?;
    if is_ignored(context, matcher, filename)? {
        return Ok(context.undefined());
    }
    let queue = get(context, data, "queue")?;
    let options = get(context, data, "options")?;
    let capacity = queue_capacity(context, options)?;
    let record = context.object_rooted()?;
    if queue_length(context, queue)? < capacity {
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
        install_members(
            context,
            record,
            &[
                Member::Data(Key::Name("value"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[value],
        )?;
        call(context, "push", queue, &[record])?;
        settle(context, data)?;
    } else {
        overflow(context, data, queue, options, record, capacity)?;
    }
    Ok(context.undefined())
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
        Plain::Error,
        crate::modules::codes::FS_WATCH_QUEUE_OVERFLOW,
        &format!("fs.watch() queued more than {capacity} events"),
    )?;
    install_members(
        context,
        record,
        &[
            Member::Data(Key::Name("error"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[error],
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
        install_members(
            context,
            data,
            &[
                Member::Data(Key::Name("phase"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[phase],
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
