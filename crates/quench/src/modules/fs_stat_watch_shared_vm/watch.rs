//! `fs.watch` and `fs.watchFile` registration: the watcher cache, its references and listeners.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;
use crate::modules::fs_watch_shared_vm::LISTENER_ARGUMENT;

pub(crate) fn watch(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let filename = args.first().copied().unwrap_or_else(|| context.undefined());
    let path = resolved_path(context, filename)?;
    let supplied = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let listener = args
        .get(LISTENER_ARGUMENT)
        .copied()
        .unwrap_or_else(|| context.undefined());
    let (options, listener) = watch_options(context, supplied, listener)?;
    let cached = node_state(context)
        .borrow()
        .modules
        .fs_stat_watch
        .cache
        .get(&path)
        .copied();
    let watcher = match cached {
        Some(watcher) => reuse_watcher(context, watcher)?,
        None => create_watcher(context, options, path)?,
    };
    let add = get(context, watcher, "addListener")?;
    let change = context.string_rooted("change");
    context.call_rooted(add, watcher, &[change, listener])?;
    Ok(watcher)
}

/// The poll options object, and the listener: a supplied options object is copied in.
fn watch_options(
    context: &mut NativeContext<'_>,
    supplied: RootId,
    mut listener: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let options = context.object_rooted()?;
    let default_interval = context.number(f64::from(DEFAULT_POLL_INTERVAL_MS));
    let persistent = context.boolean(true);
    install_members(
        context,
        options,
        &[
            Member::Data(Key::Name("interval"), DataValue::Capture(0)),
            Member::Data(Key::Name("persistent"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[default_interval, persistent],
    )?;
    let object = context.is_object_rooted(supplied)? && !context.is_callable_rooted(supplied)?;
    if object {
        for key in context.enumerable_own_keys_rooted(supplied, true, true)? {
            let value = context.get_property_rooted(supplied, key)?;
            install_members(
                context,
                options,
                &[
                    Member::Data(Key::Rooted(key), DataValue::Capture(0)),
                ],
                Attrs::ENUMERABLE,
                &[value],
            )?;
        }
    } else {
        listener = supplied;
    }
    if !context.is_callable_rooted(listener)? {
        let error = crate::modules::util_shared_vm::argument_type_error(
            context, listener, "listener", "function",
        )?;
        return Err(crate::modules::net_options_shared_vm::validator_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    }
    Ok((options, listener))
}

fn reuse_watcher(context: &mut NativeContext<'_>, watcher: RootId) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let index = find(context, watcher)?
        .ok_or_else(|| RootedError::host("cached stat watcher lost identity"))?;
    let mut state = shared.borrow_mut();
    let entry = &mut state.modules.fs_stat_watch.watchers[index];
    entry.references += 1;
    entry.max_references += 1;
    Ok(watcher)
}

fn create_watcher(
    context: &mut NativeContext<'_>,
    options: RootId,
    path: PathBuf,
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let bigint = get(context, options, "bigint")?;
    let bigint = context
        .rooted_value(bigint)
        .and_then(|value| value.as_bool())
        == Some(true);
    let persistent = get(context, options, "persistent")?;
    let persistent = context.truthy_rooted(persistent)?;
    let interval_value = get(context, options, "interval")?;
    let interval = Duration::from_millis(u64::from(interval(context, interval_value)?));
    let (identity, watcher, cache_root) = new_watcher_roots(context, &shared)?;
    let mut state = shared.borrow_mut();
    state.modules.fs_stat_watch.watchers.push(Watcher {
        identity,
        references: usize::from(persistent),
        max_references: 1,
        active: Some(Active {
            watcher,
            path: path.clone(),
            interval,
            due: Instant::now(),
            previous: PollState::Initial,
            bigint,
        }),
    });
    state.modules.fs_stat_watch.cache.insert(path, cache_root);
    Ok(watcher)
}
pub(crate) fn reference(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    let reference = args
        .get(1)
        .copied()
        .unwrap_or_else(|| context.boolean(false));
    let reference = context.truthy_rooted(reference)?;
    if let Some(index) = find(context, watcher)? {
        let shared = node_state(context);
        let mut state = shared.borrow_mut();
        let entry = &mut state.modules.fs_stat_watch.watchers[index];
        if entry.active.is_some() {
            if reference && entry.references != entry.max_references {
                entry.references += 1;
            } else if !reference && entry.references != 0 {
                entry.references -= 1;
            }
        }
    }
    Ok(watcher)
}
pub(crate) fn stop(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    if let Some(index) = find(context, watcher)? {
        let shared = node_state(context);
        let active = shared.borrow_mut().modules.fs_stat_watch.watchers[index]
            .active
            .take();
        if let Some(active) = active {
            let callback =
                context.host_function(crate::host::shared_vm::operation!("fsStatWatchStopNT"))?;
            let undefined = context.undefined();
            crate::modules::shared_event_loop::queue_next_tick(
                context,
                callback,
                undefined,
                &[watcher],
            )?;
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
            context.release_root(active.watcher);
        }
    }
    Ok(context.undefined())
}
pub(crate) fn stop_event(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    let emit = get(context, watcher, "emit")?;
    let stop = context.string_rooted("stop");
    context.call_rooted(emit, watcher, &[stop])
}
pub(crate) fn unwatch(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let filename = args.first().copied().unwrap_or_else(|| context.undefined());
    let path = resolved_path(context, filename)?;
    let shared = node_state(context);
    let Some(watcher) = shared
        .borrow()
        .modules
        .fs_stat_watch
        .cache
        .get(&path)
        .copied()
    else {
        return Ok(context.undefined());
    };
    let listener = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let index = find(context, watcher)?
        .ok_or_else(|| RootedError::host("cached stat watcher lost identity"))?;
    let count = get(context, watcher, "listenerCount")?;
    let change = context.string_rooted("change");
    if context.is_callable_rooted(listener)? {
        remove_counted_listener(context, &shared, (watcher, index), count, change, listener)?;
    } else {
        let remove = get(context, watcher, "removeAllListeners")?;
        context.call_rooted(remove, watcher, &[change])?;
        reset_references(&shared, index);
    }
    let remaining = context.call_rooted(count, watcher, &[change])?;
    if context
        .rooted_value(remaining)
        .and_then(|value| value.as_number())
        == Some(0.0)
    {
        stop_watcher(context, &shared, watcher, &path)?;
    }
    Ok(context.undefined())
}

/// A new `StatWatcher` object with its handle, the weak identity and the cache's retained root.
fn new_watcher_roots(
    context: &mut NativeContext<'_>,
    shared: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<(HostWeakRoot, RootId, RootId), RootedError> {
    let api = shared
        .borrow()
        .modules
        .fs_stat_watch
        .api
        .ok_or_else(|| RootedError::host("stat watcher API missing"))?;
    let constructor = get(context, api, "StatWatcher")?;
    let watcher = context.construct_rooted(constructor, constructor, &[])?;
    let handle = context.object_rooted()?;
    install_members(
        context,
        watcher,
        &[
            Member::Data(Key::Name("_handle"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[handle],
    )?;
    let identity = context.host_weak_root(watcher)?;
    let watcher = context.retain(watcher)?;
    let cache_root = context.retain(watcher)?;
    Ok((identity, watcher, cache_root))
}
