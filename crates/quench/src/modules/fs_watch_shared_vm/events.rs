//! Event delivery: the kernel poll, dispatch to watchers, pruning and cleanup.
use super::*;

pub(crate) fn dispatch(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = node_state(context);
    let Some(delivery) = state.borrow_mut().modules.fs_watch.deliveries.pop_front() else {
        return Ok(context.undefined());
    };
    let (target, encoding) = {
        let state = state.borrow();
        let Some(entry) = state.modules.fs_watch.handles.get(&delivery.owner) else {
            return Ok(context.undefined());
        };
        let Phase::Watching(active) = &entry.phase else {
            return Ok(context.undefined());
        };
        (active.target, active.encoding.clone())
    };
    let receiver = context.retain(target.root())?;
    let result = deliver(context, &delivery, target, &encoding, receiver);
    context.release_root(receiver);
    result
}

fn deliver(
    context: &mut NativeContext<'_>,
    delivery: &Delivery,
    target: WatchTarget,
    encoding: &str,
    receiver: RootId,
) -> Result<RootId, RootedError> {
    let filename = event_filename(context, &delivery.name, encoding)?;
    let kind = context.string_rooted(match delivery.kind {
        EventKind::Change => "change",
        EventKind::Rename => "rename",
    });
    match target {
        WatchTarget::Handle(_) => {
            let callback = get(context, receiver, "onchange")?;
            let status = context.number(0.0);
            context.call_rooted(callback, receiver, &[status, kind, filename])
        }
        WatchTarget::Watcher(_) => {
            let matcher = get(context, receiver, "_ignoreMatcher")?;
            if !is_nullish(context, matcher) {
                let ignored = context.call_rooted(matcher, receiver, &[filename])?;
                if context.truthy_rooted(ignored)? {
                    return Ok(context.undefined());
                }
            }
            let emit = get(context, receiver, "emit")?;
            let change = context.string_rooted("change");
            context.call_rooted(emit, receiver, &[change, kind, filename])
        }
    }
}

/// The event's file name as a Buffer or as a string in the watcher's encoding.
fn event_filename(
    context: &mut NativeContext<'_>,
    name: &[u8],
    encoding: &str,
) -> Result<RootId, RootedError> {
    if encoding == "buffer" {
        let bytes = context.uint8_array_rooted(name)?;
        let buffer = crate::host::shared_vm::commonjs::buffer_module(context)?;
        let constructor = get(context, buffer, "Buffer")?;
        let prototype = get(context, constructor, "prototype")?;
        context.set_prototype_rooted(bytes, prototype)?;
        Ok(bytes)
    } else {
        let units = super::super::buffer_codec::decode_units(name, encoding);
        Ok(context.string_units_rooted(&units))
    }
}

pub(crate) fn has_work(state: &State) -> bool {
    state
        .handles
        .values()
        .any(|entry| entry.referenced.has_ref() && matches!(entry.phase, Phase::Watching(_)))
}
/// Fans one kernel event out to every owner of its subscription group.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn queue_kernel_event(state: &mut State, event: super::kernel::KernelEvent) {
    let Some(group) = state.groups.get(&event.descriptor) else {
        return;
    };
    let name = event.name.unwrap_or_else(|| group.basename.clone());
    let owners = group.owners.clone();
    for owner in owners {
        state.deliveries.push_back(Delivery {
            owner,
            kind: event.kind,
            name: name.clone(),
        });
    }
}

pub(crate) fn poll(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<bool, String> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pump_kernel_event(runtime)?;
    let state = runtime.host_mut().shared_state();
    if state.borrow().modules.fs_watch.deliveries.is_empty() {
        return Ok(false);
    }
    let function = state
        .borrow()
        .modules
        .fs_watch
        .dispatch
        .ok_or("filesystem watch dispatch missing")?;
    let undefined = runtime.root(Value::UNDEFINED);
    let result = runtime.call_rooted(function, undefined, &[]);
    runtime.release_root(undefined);
    match result {
        Ok(root) => {
            runtime.release_root(root);
            Ok(true)
        }
        Err(error) => {
            super::super::process_shared_vm::route_callback_failure(runtime, program, error)?;
            Ok(true)
        }
    }
}
/// Reads the next kernel watch event, when no delivery is queued, and queues it for delivery.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn pump_kernel_event(runtime: &mut Runtime<NodeHost>) -> Result<(), String> {
    let state = runtime.host_mut().shared_state();
    if state.borrow().modules.fs_watch.deliveries.is_empty() {
        let event = state
            .borrow_mut()
            .modules
            .fs_watch
            .kernel
            .next_event()
            .map_err(|error| error.to_string())?;
        if let Some(event) = event {
            queue_kernel_event(&mut state.borrow_mut().modules.fs_watch, event);
        }
    }
    Ok(())
}
pub(crate) fn prune(runtime: &mut Runtime<NodeHost>) {
    let state = runtime.host_mut().shared_state();
    let dead = state
        .borrow()
        .modules
        .fs_watch
        .handles
        .iter()
        .filter_map(|(id, entry)| (!runtime.host_weak_root_is_live(entry.weak)).then_some(*id))
        .collect::<Vec<_>>();
    for id in dead {
        let root = stop(&mut state.borrow_mut().modules.fs_watch, id);
        if let Some(root) = root {
            runtime.release_root(root);
        }
        if let Some(entry) = state.borrow_mut().modules.fs_watch.handles.remove(&id) {
            runtime.release_host_weak_root(entry.weak);
        }
    }
}
pub(crate) fn cleanup(runtime: &mut Runtime<NodeHost>) {
    let state = runtime.host_mut().shared_state();
    let handles = std::mem::take(&mut state.borrow_mut().modules.fs_watch.handles);
    for entry in handles.into_values() {
        if let Phase::Watching(active) = entry.phase {
            runtime.release_root(active.target.root());
        }
        runtime.release_host_weak_root(entry.weak);
    }
    let mut state = state.borrow_mut();
    state.modules.fs_watch.groups.clear();
    state.modules.fs_watch.deliveries.clear();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    state.modules.fs_watch.kernel.reset();
}
