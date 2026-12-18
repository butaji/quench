//! `queueMicrotask`: the raw host queue, the Node-facing callback and the AsyncResource scope around each microtask.

use super::*;
use crate::host::shared_vm::operation;

/// Routes the global `queueMicrotask` to the host scheduler's raw queue, which Node's task queues
/// wrap, and binds the global to the raw one. The binding is lazy: the task queues load on the
/// first read of the global, so a run that never reads it loads no builtin for it.
pub(super) fn route_queue_microtask(
    context: &mut Context<'_>,
    global: RootId,
) -> Result<(), RootedError> {
    // Keep the host scheduler separate from Node's public queueMicrotask API.
    // Node's task_queues wrapper adds the AsyncResource lifecycle around each
    // callback, while internalBinding('task_queue') must remain a raw queue.
    let raw_queue_microtask = get(context, global, "queueMicrotask")?;
    let raw_queue_key = context.string_rooted("\0quench:queueMicrotaskRaw");
    context.define_data_property_rooted(
        global,
        raw_queue_key,
        raw_queue_microtask,
        false,
        false,
        true,
    )?;
    let initializer = context.host_function(operation!("taskQueueMicrotaskInitialize"))?;
    context.define_lazy_data_properties_rooted(global, &[quench_runtime::static_name!("queueMicrotask")], true, initializer)?;
    context.release_root(initializer);
    Ok(())
}

/// The lazy initializer of the global `queueMicrotask`: binds it to Node's task-queue wrapper,
/// built with the startup intrinsics in place.
pub(crate) fn initialize_task_queue_microtask(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let require = get(context, global, BOOTSTRAP_REQUIRE)?;
    // Required by name, so its builder is marked here (`link_with_reached_operations`).
    let _ = operation!("builtin:internal/process/task_queues");
    let task_queues_name = context.string_rooted("internal/process/task_queues");
    let undefined = context.undefined();
    let task_queues = context.call_rooted(require, undefined, &[task_queues_name])?;
    let queue_microtask = get(context, task_queues, "queueMicrotask")?;
    let key = context.string_rooted("queueMicrotask");
    context.define_data_property_rooted(global, key, queue_microtask, true, true, true)?;
    Ok(undefined)
}

/// `queueMicrotask(callback)`: with no context to carry the callback is the microtask itself, else it
/// runs in a `Microtask` AsyncResource's scope, destroyed after it; async_hooks loads on the first
/// such callback. A non-function throws `ERR_INVALID_ARG_TYPE`, as Node's `validateFunction` does.
pub(crate) fn queue_microtask(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = context.host_function_data()?;
    let undefined = context.undefined();
    let callback = args.first().copied().unwrap_or(undefined);
    crate::modules::async_hooks_shared_vm::validate_function(context, callback, "callback")?;
    // Node's fast path (`internal/process/task_queues`): the callback itself is the microtask.
    if !crate::modules::async_hooks_shared_vm::microtask_carries_context(context)? {
        return context
            .queue_microtask_rooted(callback, &[])
            .map(|()| undefined);
    }
    let enqueue = get(context, state, "enqueue")?;
    let resource = microtask_resource(context, state, callback)?;
    let job = context.host_function_with_data(operation!("taskQueueMicrotaskJob"), resource)?;
    context.call_rooted(enqueue, undefined, &[job])
}

/// The `Microtask` AsyncResource that carries `callback` into its job's scope, its destroy manual.
/// The async_hooks module loads on first use.
fn microtask_resource(
    context: &mut Context<'_>,
    state: RootId,
    callback: RootId,
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let mut resource_class = get(context, state, "AsyncResource")?;
    if context
        .rooted_value(resource_class)
        .is_some_and(|value| value.is_undefined())
    {
        let require = get(context, state, "require")?;
        let name = context.string_rooted("async_hooks");
        let hooks = context.call_rooted(require, undefined, &[name])?;
        resource_class = get(context, hooks, "AsyncResource")?;
        set(context, state, "AsyncResource", resource_class)?;
    }
    let options = context.object_rooted()?;
    let yes = context.boolean(true);
    set(context, options, "requireManualDestroy", yes)?;
    let kind = context.string_rooted("Microtask");
    let resource = context.construct_rooted(resource_class, resource_class, &[kind, options])?;
    set(context, resource, "callback", callback)?;
    Ok(resource)
}

/// A queued microtask: runs its callback in its resource's scope.
pub(crate) fn queue_microtask_job(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let resource = context.host_function_data()?;
    let run = context.host_function_with_data(operation!("taskQueueMicrotaskRun"), resource)?;
    let scope = get(context, resource, "runInAsyncScope")?;
    context.call_rooted(scope, resource, &[run])
}

/// The scope's body: the callback, then the resource's destroy, whatever the callback did.
pub(crate) fn queue_microtask_run(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let resource = context.host_function_data()?;
    let callback = get(context, resource, "callback")?;
    let result = context.call_rooted(callback, resource, &[]);
    let destroy = get(context, resource, "emitDestroy")?;
    context.call_rooted(destroy, resource, &[])?;
    result
}
