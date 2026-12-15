//! One pending next() owns its listener, resolver, and optional abort subscription.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::{closed, method, operation};
use crate::modules::js::{get, is_nullish, node_state};
use quench_runtime::{NativeContext, RootId, RootedError};

fn done(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let result = context.null_object_rooted()?;
    let yes = context.boolean(true);
    install_members(
        context,
        result,
        &[
            Member::Data(Key::Name("done"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[yes],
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
    let executor = context.host_function_with_data(
        crate::host::shared_vm::operation!("fsRecursiveIteratorExecutor"),
        data,
    )?;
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
    let callback = context.host_function_with_data(
        crate::host::shared_vm::operation!("fsRecursiveIteratorChange"),
        data,
    )?;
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
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("signal"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[signal],
    )?;
    let abort = context.host_function_with_data(
        crate::host::shared_vm::operation!("fsRecursiveIteratorAbort"),
        data,
    )?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("abort"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[abort],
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
    install_members(
        context,
        result,
        &[
            Member::Data(Key::Name("value"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[value],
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
    let error = super::super::promise::abort_error(context, signal)?;
    let reject = get(context, data, "reject")?;
    let undefined = context.undefined();
    context.call_rooted(reject, undefined, &[error])
}
