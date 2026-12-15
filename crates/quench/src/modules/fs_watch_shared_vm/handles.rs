//! Watch handle identity, reference counting and the FSWatcher close protocol.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;

pub(super) fn handle_id(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<u64, RootedError> {
    let state = node_state(context);
    for (id, entry) in &state.borrow().modules.fs_watch.handles {
        if let Some(candidate) = context.resolve_host_weak_root(entry.weak) {
            if context.strict_equal_rooted(candidate, handle)? {
                return Ok(*id);
            }
        }
    }
    let error = context.type_error_rooted("Illegal invocation")?;
    Err(context.throw(error))
}
pub(super) fn stop(state: &mut State, id: u64) -> Option<RootId> {
    let entry = state.handles.get_mut(&id)?;
    let phase = std::mem::replace(&mut entry.phase, Phase::Stopped);
    let Phase::Watching(active) = phase else {
        entry.phase = phase;
        return None;
    };
    if let Some(group) = state.groups.get_mut(&active.descriptor) {
        group.owners.retain(|owner| *owner != id);
        if group.owners.is_empty() {
            state.groups.remove(&active.descriptor);
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            state.kernel.unsubscribe(active.descriptor);
        }
    }
    Some(active.target.root())
}
pub(crate) fn handle_close(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = args.first().copied().unwrap_or_else(|| context.undefined());
    let id = handle_id(context, handle)?;
    let state = node_state(context);
    let root = stop(&mut state.borrow_mut().modules.fs_watch, id);
    if let Some(root) = root {
        context.release_root(root);
    }
    Ok(context.undefined())
}
pub(crate) fn handle_ref(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = args.first().copied().unwrap_or_else(|| context.undefined());
    let id = handle_id(context, handle)?;
    let refed = args
        .get(1)
        .copied()
        .map(|value| context.truthy_rooted(value))
        .transpose()?
        .unwrap_or(false);
    node_state(context)
        .borrow_mut()
        .modules
        .fs_watch
        .handles
        .get_mut(&id)
        .expect("resolved handle")
        .referenced = RefState::from(refed);
    Ok(context.undefined())
}
pub(crate) fn handle_has_ref(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = args.first().copied().unwrap_or_else(|| context.undefined());
    let id = handle_id(context, handle)?;
    let referenced = node_state(context)
        .borrow()
        .modules
        .fs_watch
        .handles
        .get(&id)
        .expect("resolved handle")
        .referenced
        .has_ref();
    Ok(context.boolean(referenced))
}
pub(crate) fn handle_initialized(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = args.first().copied().unwrap_or_else(|| context.undefined());
    let id = handle_id(context, handle)?;
    let initialized = !matches!(
        node_state(context)
            .borrow()
            .modules
            .fs_watch
            .handles
            .get(&id)
            .expect("resolved handle")
            .phase,
        Phase::Unstarted
    );
    Ok(context.boolean(initialized))
}
pub(crate) fn close(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    let handle = get(context, watcher, "_handle")?;
    if context
        .rooted_value(handle)
        .is_some_and(|value| value.is_null())
    {
        return Ok(context.undefined());
    }
    let id = handle_id(context, handle)?;
    let state = node_state(context);
    if matches!(
        state
            .borrow()
            .modules
            .fs_watch
            .handles
            .get(&id)
            .expect("resolved handle")
            .phase,
        Phase::Unstarted
    ) {
        return Ok(context.undefined());
    }
    handle_close(context, handle, &[handle])?;
    let null = context.null();
    install_members(
        context,
        watcher,
        &[
            Member::Data(Key::Name("_handle"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[null],
    )?;
    let callback = context.host_function(crate::host::shared_vm::operation!("fsWatchCloseNT"))?;
    let undefined = context.undefined();
    super::super::shared_event_loop::queue_next_tick(context, callback, undefined, &[watcher])?;
    Ok(undefined)
}
pub(crate) fn reference(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    let handle = get(context, watcher, "_handle")?;
    if context.truthy_rooted(handle)? {
        let handle = get(context, watcher, "_handle")?;
        let refed = args
            .get(1)
            .copied()
            .unwrap_or_else(|| context.boolean(false));
        let name = if context.truthy_rooted(refed)? {
            "ref"
        } else {
            "unref"
        };
        let method = get(context, handle, name)?;
        context.call_rooted(method, handle, &[])?;
    }
    Ok(watcher)
}
pub(crate) fn abort(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = context.host_function_data()?;
    let close = get(context, watcher, "close")?;
    context.call_rooted(close, watcher, &[])
}
pub(crate) fn detach_abort(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let signal = get(context, data, "signal")?;
    let listener = get(context, data, "listener")?;
    let remove = get(context, signal, "removeEventListener")?;
    let event = context.string_rooted("abort");
    context.call_rooted(remove, signal, &[event, listener])?;
    Ok(context.undefined())
}
pub(crate) fn close_event(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    let emit = get(context, watcher, "emit")?;
    let event = context.string_rooted("close");
    context.call_rooted(emit, watcher, &[event])
}
