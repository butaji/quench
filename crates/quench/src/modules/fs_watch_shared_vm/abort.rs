//! Ties a watch to an `AbortSignal`: an aborted signal closes the watcher.

use super::*;

/// Aborts `watcher` when `signal` aborts: at once if it already has, else on its `abort` event.
pub(super) fn attach_signal(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    signal: RootId,
) -> Result<(), RootedError> {
    if is_nullish(context, signal) || !context.truthy_rooted(signal)? {
        return Ok(());
    }
    let aborted = get(context, signal, "aborted")?;
    let abort = context
        .host_function_with_data(crate::host::shared_vm::operation!("fsWatchAbort"), watcher)?;
    if context.truthy_rooted(aborted)? {
        let undefined = context.undefined();
        crate::modules::shared_event_loop::queue_next_tick(context, abort, undefined, &[])
    } else {
        listen_for_abort(context, watcher, signal, abort)
    }
}

/// Subscribes `abort` to the signal's `abort` event under the events API's `resistKey`, and
/// detaches it when the watcher closes.
fn listen_for_abort(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    signal: RootId,
    abort: RootId,
) -> Result<(), RootedError> {
    let add = get(context, signal, "addEventListener")?;
    let event = context.string_rooted("abort");
    let state = node_state(context);
    let events = state
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("event API missing"))?;
    let resist = get(context, events, "resistKey")?;
    let options = context.null_object_rooted()?;
    let yes = context.boolean(true);
    define_data(
        context,
        options,
        &[(Key::Rooted(resist), yes)],
        Attrs::ENUMERABLE,
    )?;
    context.call_rooted(add, signal, &[event, abort, options])?;
    detach_on_close(context, watcher, signal, abort)
}

/// Makes the watcher's `close` detach `abort` from the signal: the detach function holds the
/// signal and the listener.
fn detach_on_close(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    signal: RootId,
    abort: RootId,
) -> Result<(), RootedError> {
    let data = context.object_rooted()?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("signal"), DataValue::Capture(0)),
            Member::Data(Key::Name("listener"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[signal, abort],
    )?;
    let detach = context.host_function_with_data(
        crate::host::shared_vm::operation!("fsWatchDetachAbort"),
        data,
    )?;
    let once = get(context, watcher, "once")?;
    let close = context.string_rooted("close");
    context.call_rooted(once, watcher, &[close, detach])?;
    Ok(())
}
