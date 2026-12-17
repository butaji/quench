//! One pending next() owns its listener, resolver, and optional abort subscription.
use super::{closed, method, operation};
use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::host_members::define_data;
use crate::modules::js::{get, is_nullish, node_state};
use crate::modules::node_errors_shared_vm::{abort_error, AbortLayout, Cause, ABORTED};
use quench_runtime::{NativeContext, RootId, RootedError};

fn done(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let result = context.null_object_rooted()?;
    let yes = context.boolean(true);
    define_data(
        context,
        result,
        &[(Key::Name("done"), yes)],
        Attrs::ENUMERABLE,
    )?;
    Ok(result)
}
pub(crate) fn iterate(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    operation(context, "makeIterator", undefined, args)
}
pub(crate) fn next(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let owner = args.first().copied().unwrap_or_else(|| context.undefined());
    let state = args.get(1).copied().unwrap_or_else(|| context.undefined());
    if closed(context, state)? {
        return done(context);
    }
    let data = context.object_rooted()?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("owner"), DataValue::Capture(0)),
            Member::Data(Key::Name("state"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[owner, state],
    )?;
    let executor =
        context.host_function_with_data(operation!("fsRecursiveIteratorExecutor"), data)?;
    let global = context.global_root()?;
    let promise = get(context, global, "Promise")?;
    context.construct_rooted(promise, promise, &[executor])
}
pub(crate) fn finish(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let owner = args.first().copied().unwrap_or_else(|| context.undefined());
    method(context, owner, "close")?;
    done(context)
}
pub(crate) fn executor(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let resolve = args.first().copied().unwrap_or_else(|| context.undefined());
    let reject = args.get(1).copied().unwrap_or_else(|| context.undefined());
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("resolve"), DataValue::Capture(0)),
            Member::Data(Key::Name("reject"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[resolve, reject],
    )?;
    let owner = get(context, data, "owner")?;
    let state = get(context, data, "state")?;
    let options = get(context, state, "options")?;
    let signal = get(context, options, "signal")?;
    if !is_nullish(context, signal) {
        if let Some(aborted) = watch_abort(context, data, signal)? {
            return Ok(aborted);
        }
    }
    let callback =
        context.host_function_with_data(operation!("fsRecursiveIteratorChange"), data)?;
    let once = get(context, owner, "once")?;
    let change = context.string_rooted("change");
    context.call_rooted(once, owner, &[change, callback])?;
    Ok(context.undefined())
}
/// Listens for the signal's abort; `Some` is the abort's result when the signal already fired.
fn watch_abort(
    context: &mut NativeContext<'_>,
    data: RootId,
    signal: RootId,
) -> Result<Option<RootId>, RootedError> {
    define_data(
        context,
        data,
        &[(Key::Name("signal"), signal)],
        Attrs::ENUMERABLE,
    )?;
    let abort = context.host_function_with_data(operation!("fsRecursiveIteratorAbort"), data)?;
    define_data(
        context,
        data,
        &[(Key::Name("abort"), abort)],
        Attrs::ENUMERABLE,
    )?;
    let aborted = get(context, signal, "aborted")?;
    if context.truthy_rooted(aborted)? {
        let undefined = context.undefined();
        return context.call_rooted(abort, undefined, &[]).map(Some);
    }
    let add = get(context, signal, "addEventListener")?;
    let event = context.string_rooted("abort");
    let shared = node_state(context);
    let events = shared
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("event API missing"))?;
    let options = get(context, events, "abortListenerOptions")?;
    context.call_rooted(add, signal, &[event, abort, options])?;
    Ok(None)
}
pub(crate) fn change(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let signal = get(context, data, "signal")?;
    if !is_nullish(context, signal) {
        let abort = get(context, data, "abort")?;
        let remove = get(context, signal, "removeEventListener")?;
        let event = context.string_rooted("abort");
        context.call_rooted(remove, signal, &[event, abort])?;
    }
    let value = context.object_rooted()?;
    let kind = args.first().copied().unwrap_or_else(|| context.undefined());
    let filename = args.get(1).copied().unwrap_or_else(|| context.undefined());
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
    let result = context.null_object_rooted()?;
    define_data(
        context,
        result,
        &[(Key::Name("value"), value)],
        Attrs::ENUMERABLE,
    )?;
    let resolve = get(context, data, "resolve")?;
    let undefined = context.undefined();
    context.call_rooted(resolve, undefined, &[result])
}
pub(crate) fn abort(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let owner = get(context, data, "owner")?;
    method(context, owner, "close")?;
    let signal = get(context, data, "signal")?;
    let prototype = super::super::promise::abort_prototype(context)?;
    let error = abort_error(
        context,
        ABORTED,
        AbortLayout::CauseFirst,
        Some(Cause::Reason(signal)),
        Some(prototype),
    )?;
    let reject = get(context, data, "reject")?;
    let undefined = context.undefined();
    context.call_rooted(reject, undefined, &[error])
}
