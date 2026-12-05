//! Promise identities, promise hooks and the Promise job boundary.

use super::*;

/// A promise's async-hooks identity, made only while promises are tracked
/// (`SharedAsyncHooksState::tracks_promises`): an untracked promise holds no id, trigger or
/// resource entry for a later destroy.
pub(crate) fn create_promise_context(
    shared: &Rc<RefCell<crate::host::SharedNodeState>>,
    parent: Option<quench_runtime::HostExecutionContext>,
) -> Option<quench_runtime::HostExecutionContext> {
    let mut state = shared.borrow_mut();
    if !state.async_hooks.tracks_promises() {
        return None;
    }
    let trigger = parent.map_or_else(
        || state.async_hooks.default_trigger_async_id(),
        |id| id.0 as f64,
    );
    let id = state.async_hooks.identity.allocate_async_id();
    state
        .async_hooks
        .context_triggers
        .insert(id, trigger as i64);
    if state.async_hooks.observes_promise_hooks() {
        state
            .async_hooks
            .promise_parents
            .insert(id, parent.map(|id| id.0));
    }
    Some(quench_runtime::HostExecutionContext(id))
}

pub(crate) fn initialize_promise(
    context: &mut NativeContext<'_>,
    promise: RootId,
    resource: quench_runtime::HostExecutionContext,
) -> Result<(), RootedError> {
    // A promise is weakly tracked only while an init or destroy hook can observe it; its
    // identity and job context need no record (`tracks_promise_lifecycle_resources`).
    if !node_state(context)
        .borrow()
        .async_hooks
        .tracks_promise_lifecycle_resources()
    {
        return Ok(());
    }
    // A long run of promises can stay within one event-loop turn, where the turn-end prune
    // never comes: every new promise first prunes the table once a collection has run since
    // the last prune, so it holds only promises that may still be live.
    let prune_due = node_state(context)
        .borrow()
        .async_hooks
        .promise_resources_pruned_epoch
        != context.collection_epoch();
    if prune_due {
        prune_promise_resources(context)?;
    }
    let weak = context.host_weak_root(promise)?;
    node_state(context)
        .borrow_mut()
        .async_hooks
        .promise_resources
        .insert(resource.0, weak);
    if node_state(context)
        .borrow()
        .async_hooks
        .observes_promise_hooks()
    {
        emit_promise_init(context, promise, resource)?;
    }
    emit_init(context, promise, "PROMISE", resource.0)
}

/// V8's promise `init` hook: the new promise and the live promise it was chained from, if any
/// (`SharedAsyncHooksState::promise_parents`).
pub(super) fn emit_promise_init(
    context: &mut NativeContext<'_>,
    promise: RootId,
    resource: quench_runtime::HostExecutionContext,
) -> Result<(), RootedError> {
    let parent_weak = {
        let shared = node_state(context);
        let shared = shared.borrow();
        let hooks = &shared.async_hooks;
        hooks
            .promise_parents
            .get(&resource.0)
            .copied()
            .flatten()
            .and_then(|id| hooks.promise_resources.get(&id).copied())
    };
    let parent = parent_weak.and_then(|weak| context.resolve_host_weak_root(weak));
    let undefined = context.undefined();
    let result = crate::modules::promise_hooks_shared_vm::emit(
        context,
        crate::modules::promise_hooks_shared_vm::Kind::Init,
        &[promise, parent.unwrap_or(undefined)],
    );
    if let Some(parent) = parent {
        context.release_root(parent);
    }
    result
}

/// Find the async-hooks identity assigned to a Promise without making the
/// promise strongly reachable in shared state. Unhandled rejections are
/// reported after Promise jobs have unwound, so their resource has to be
/// recovered from the weak Promise table before routing the rejection.
pub(crate) fn promise_async_id(
    runtime: &mut Runtime<NodeHost>,
    promise: RootId,
) -> Result<Option<u64>, RootedError> {
    let entries = runtime
        .host_mut()
        .shared_state()
        .borrow()
        .async_hooks
        .promise_resources
        .iter()
        .map(|(id, weak)| (*id, *weak))
        .collect::<Vec<_>>();
    for (id, weak) in entries {
        let Some(candidate) = runtime.resolve_host_weak_root(weak) else {
            continue;
        };
        let matches = runtime.rooted_value(candidate) == runtime.rooted_value(promise);
        runtime.release_root(candidate);
        if matches {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

pub(crate) fn prune_promises(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    prune_promise_resources(context)?;
    Ok(context.undefined())
}

/// Releases the weak references of collected promises and queues their destroy hooks.
pub(super) fn prune_promise_resources(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let epoch = context.collection_epoch();
    let shared = node_state(context);
    shared
        .borrow_mut()
        .async_hooks
        .promise_resources_pruned_epoch = epoch;
    let entries: Vec<_> = shared
        .borrow()
        .async_hooks
        .promise_resources
        .iter()
        .map(|(&id, &weak)| (id, weak))
        .collect();
    for (id, weak) in entries {
        if context.resolve_host_weak_root(weak).is_none() {
            shared
                .borrow_mut()
                .async_hooks
                .promise_resources
                .remove(&id);
            context.release_host_weak_root(weak);
            queue_destroy(context, id)?;
        }
    }
    Ok(())
}

/// The weak promise of resource `id` that V8's promise hooks report, while they are observed.
pub(super) fn promise_hook_target(
    state: &crate::modules::async_hooks_state::SharedAsyncHooksState,
    id: u64,
) -> Option<quench_runtime::HostWeakRoot> {
    state
        .observes_promise_hooks()
        .then(|| state.promise_resources.get(&id).copied())
        .flatten()
}

pub(crate) fn promise_job_boundary(
    context: &mut NativeContext<'_>,
    snapshot: quench_runtime::HostExecutionContext,
    before: bool,
) -> Result<(), RootedError> {
    let shared = node_state(context);
    if before && promise_prune_due(context) {
        prune_promise_resources(context)?;
    }
    let resource = tracked_job(&mut shared.borrow_mut().async_hooks, snapshot.0).resource;
    let Some(resource) = resource else {
        return Ok(());
    };
    let kind = if before {
        crate::modules::async_hook_registry_shared_vm::HookKind::Before
    } else {
        crate::modules::async_hook_registry_shared_vm::HookKind::After
    };
    // V8's promise `before` hook runs ahead of async_hooks' and its `after` hook behind.
    let promise_weak = promise_hook_target(&shared.borrow().async_hooks, resource);
    if before {
        emit_promise_hook(context, promise_weak, before)?;
    }
    if crate::modules::async_hook_registry_shared_vm::has_hooks(context, kind) {
        let id = context.number(resource as f64);
        crate::modules::async_hook_registry_shared_vm::emit(context, kind, &[id])?;
    }
    if !before {
        emit_promise_hook(context, promise_weak, before)?;
    }
    Ok(())
}

/// A long run of promise jobs can stay within one event-loop turn, where the turn-end prune
/// never comes: prune once a collection has run since the last prune, so the table holds only
/// promises that may still be live.
fn promise_prune_due(context: &mut NativeContext<'_>) -> bool {
    let shared = node_state(context);
    let state = shared.borrow();
    !state.async_hooks.promise_resources.is_empty()
        && state.async_hooks.promise_resources_pruned_epoch != context.collection_epoch()
}

/// Runs V8's promise hook for the job's promise, if that promise is still alive.
fn emit_promise_hook(
    context: &mut NativeContext<'_>,
    promise_weak: Option<quench_runtime::HostWeakRoot>,
    before: bool,
) -> Result<(), RootedError> {
    let Some(promise) = promise_weak.and_then(|weak| context.resolve_host_weak_root(weak)) else {
        return Ok(());
    };
    let promise_kind = if before {
        crate::modules::promise_hooks_shared_vm::Kind::Before
    } else {
        crate::modules::promise_hooks_shared_vm::Kind::After
    };
    let result = crate::modules::promise_hooks_shared_vm::emit(context, promise_kind, &[promise]);
    context.release_root(promise);
    result
}

pub(crate) fn promise_settled(
    context: &mut NativeContext<'_>,
    resource: quench_runtime::HostExecutionContext,
) -> Result<(), RootedError> {
    let weak = promise_hook_target(&node_state(context).borrow().async_hooks, resource.0);
    if let Some(promise) = weak.and_then(|weak| context.resolve_host_weak_root(weak)) {
        let result = crate::modules::promise_hooks_shared_vm::emit(
            context,
            crate::modules::promise_hooks_shared_vm::Kind::Settled,
            &[promise],
        );
        context.release_root(promise);
        result?;
    }
    let kind = crate::modules::async_hook_registry_shared_vm::HookKind::PromiseResolve;
    if !crate::modules::async_hook_registry_shared_vm::has_hooks(context, kind) {
        return Ok(());
    }
    let id = context.number(resource.0 as f64);
    crate::modules::async_hook_registry_shared_vm::emit(context, kind, &[id])
}
