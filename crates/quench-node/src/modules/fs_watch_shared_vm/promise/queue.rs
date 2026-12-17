//! The consumer's FIFO of events and errors, and settling a pending `next()` from it.
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::js::{get, is_nullish};
use crate::modules::node_errors_shared_vm::{abort_error, AbortLayout, Cause, ABORTED};
use quench_runtime::{NativeContext, RootId, RootedError};

use super::{abort_prototype, call, finish};

pub(super) fn queue_length(
    context: &mut NativeContext<'_>,
    queue: RootId,
) -> Result<f64, RootedError> {
    let length = get(context, queue, "length")?;
    context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("watch queue has invalid length"))
}

pub(super) fn clear_queue(
    context: &mut NativeContext<'_>,
    queue: RootId,
) -> Result<(), RootedError> {
    let zero = context.number(0.0);
    context.set_named_property_rooted(queue, "length", zero)?;
    Ok(())
}

pub(super) fn result(
    context: &mut NativeContext<'_>,
    item: Option<RootId>,
) -> Result<RootId, RootedError> {
    let result = context.null_object_rooted()?;
    if let Some(item) = item {
        define_data(
            context,
            result,
            &[(Key::Name("value"), item)],
            Attrs::ENUMERABLE,
        )?;
    }
    let done = context.boolean(item.is_none());
    define_data(
        context,
        result,
        &[(Key::Name("done"), done)],
        Attrs::ENUMERABLE,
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

pub(super) fn signal(context: &mut NativeContext<'_>, data: RootId) -> Result<RootId, RootedError> {
    let options = get(context, data, "options")?;
    get(context, options, "signal")
}

pub(super) fn is_closed(
    context: &mut NativeContext<'_>,
    data: RootId,
) -> Result<bool, RootedError> {
    let phase = get(context, data, "phase")?;
    Ok(context.string_text(phase)?.as_deref() == Some("closed"))
}

pub(super) fn settle(context: &mut NativeContext<'_>, data: RootId) -> Result<(), RootedError> {
    let pending = get(context, data, "pending")?;
    if is_nullish(context, pending) {
        return Ok(());
    }
    if let Some((rejected, value)) = next_outcome(context, data)? {
        let function = get(
            context,
            pending,
            if rejected { "reject" } else { "resolve" },
        )?;
        let null = context.null();
        define_data(
            context,
            data,
            &[(Key::Name("pending"), null)],
            Attrs::ENUMERABLE,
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

/// What a pending `next()` settles with now: a queued item or error, the end of a closed watch,
/// or the abort of its signal.
fn next_outcome(
    context: &mut NativeContext<'_>,
    data: RootId,
) -> Result<Option<(bool, RootId)>, RootedError> {
    if let Some(item) = take(context, data)? {
        return Ok(Some(item));
    }
    if is_closed(context, data)? {
        return Ok(Some((false, result(context, None)?)));
    }
    aborted_outcome(context, data)
}

/// The rejection with an `AbortError` once the watch's signal has aborted, when it has.
fn aborted_outcome(
    context: &mut NativeContext<'_>,
    data: RootId,
) -> Result<Option<(bool, RootId)>, RootedError> {
    let signal = signal(context, data)?;
    if is_nullish(context, signal) {
        return Ok(None);
    }
    let aborted = get(context, signal, "aborted")?;
    if !context.truthy_rooted(aborted)? {
        return Ok(None);
    }
    let prototype = abort_prototype(context)?;
    let error = abort_error(
        context,
        ABORTED,
        AbortLayout::CauseFirst,
        Some(Cause::Reason(signal)),
        Some(prototype),
    )?;
    Ok(Some((true, error)))
}
