//! `AsyncResource#runInAsyncScope` entry and exit, and resource destruction.

use super::*;
use crate::host::shared_vm::operation;

/// The async context `AsyncResource#runInAsyncScope` replaced, which its exit restores
/// (`exit_async_scope`), and the resource it entered, retained while the scope lasts.
pub(crate) struct EnteredScope {
    id: u64,
    resource: RootId,
    previous_id: u64,
    previous_trigger: i64,
    previous_store: StoreContext,
    previous_resource: Option<(u64, RootId)>,
}

/// `AsyncResource#runInAsyncScope`'s entry: the resource's async context becomes current and
/// the `before` hooks run, after which the guest calls `fn` and leaves the scope
/// (`exit_async_scope`) however the call completes, as Node's `try`/`finally` does. A throw
/// from a `before` hook leaves the scope at once, without the `after` hooks.
pub(crate) fn enter_async_scope(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(callback) = args.first().copied() else {
        return invalid_function(context, "fn");
    };
    if !context.is_callable_rooted(callback)? {
        return invalid_function(context, "fn");
    }
    let id = number_property(context, receiver, ASYNC_ID)?
        .ok_or_else(|| RootedError::host("AsyncResource has no async ID"))?;
    let resource = context.retain(receiver)?;
    push_entered_scope(context, id, resource);
    let id_value = context.number(id as f64);
    if let Err(error) = crate::modules::async_hook_registry_shared_vm::emit(
        context,
        crate::modules::async_hook_registry_shared_vm::HookKind::Before,
        &[id_value],
    ) {
        leave_entered_scope(context);
        return Err(error);
    }
    Ok(context.undefined())
}

/// Makes resource `id` the current async context, recording the context it replaces.
fn push_entered_scope(context: &mut NativeContext<'_>, id: u64, resource: RootId) {
    let state = node_state(context);
    let identity = state.borrow().async_hooks.identity.clone();
    let trigger = state
        .borrow()
        .async_hooks
        .context_triggers
        .get(&id)
        .copied()
        .unwrap_or(crate::modules::async_hooks_state::ROOT_TRIGGER_ASYNC_ID);
    let scope = EnteredScope {
        id,
        resource,
        previous_store: identity.store_context(),
        previous_id: identity.replace_current_async_id(id),
        previous_trigger: identity.replace_current_trigger_id(trigger),
        previous_resource: state
            .borrow_mut()
            .async_hooks
            .scoped_resource
            .replace((id, resource)),
    };
    state.borrow_mut().async_hooks.entered_scopes.push(scope);
}

/// `AsyncResource#runInAsyncScope`'s exit: the `after` hooks of the innermost entered scope
/// run, then the context it replaced is current again.
pub(crate) fn exit_async_scope(
    context: &mut NativeContext<'_>,
    _receiver: RootId,
    _args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = node_state(context)
        .borrow()
        .async_hooks
        .entered_scopes
        .last()
        .map(|scope| scope.id)
        .ok_or_else(|| RootedError::host("AsyncResource scope was not entered"))?;
    let id_value = context.number(id as f64);
    let after = crate::modules::async_hook_registry_shared_vm::emit(
        context,
        crate::modules::async_hook_registry_shared_vm::HookKind::After,
        &[id_value],
    );
    leave_entered_scope(context);
    after.map(|_| context.undefined())
}

/// Restores the context the innermost entered scope replaced and releases its resource.
pub(super) fn leave_entered_scope(context: &mut NativeContext<'_>) {
    let state = node_state(context);
    let Some(scope) = state.borrow_mut().async_hooks.entered_scopes.pop() else {
        return;
    };
    let identity = state.borrow().async_hooks.identity.clone();
    identity.replace_current_async_id(scope.previous_id);
    identity.replace_current_trigger_id(scope.previous_trigger);
    identity.replace_store_context(scope.previous_store);
    state.borrow_mut().async_hooks.scoped_resource = scope.previous_resource;
    context.release_root(scope.resource);
}

pub(super) fn queue_destroy(context: &mut NativeContext<'_>, id: u64) -> Result<(), RootedError> {
    if !crate::modules::async_hook_registry_shared_vm::has_hooks(
        context,
        crate::modules::async_hook_registry_shared_vm::HookKind::Destroy,
    ) {
        return Ok(());
    }
    let data = context.number(id as f64);
    let callback = context.host_function(operation!("asyncDestroyDispatch"))?;
    let callback = context.retain(callback)?;
    let undefined = context.undefined();
    let receiver = context.retain(undefined)?;
    // Node drains async destroy hooks from its next-tick destroy queue. This
    // ordering lets an explicitly queued destroy run before a following
    // setImmediate callback, while keeping destroy callbacks asynchronous.
    let data = context.retain(data)?;
    node_state(context)
        .borrow_mut()
        .scheduler
        .queue_shared_next_tick(crate::modules::shared_event_loop::SharedCallback {
            execution: None,
            callback,
            receiver,
            args: vec![data],
        });
    Ok(())
}

pub(crate) fn queue_destroy_async_id(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let id = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .filter(|id| id.is_finite() && *id >= 0.0 && id.fract() == 0.0)
        .ok_or_else(|| RootedError::host("invalid async destruction identity"))?
        as u64;
    queue_destroy(context, id)?;
    Ok(context.undefined())
}

pub(crate) fn destroy_dispatch(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("async destruction identity missing"))?;
    crate::modules::async_hook_registry_shared_vm::emit(
        context,
        crate::modules::async_hook_registry_shared_vm::HookKind::Destroy,
        &[id],
    )?;
    Ok(context.undefined())
}
pub(crate) fn emit_destroy(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = number_property(context, receiver, ASYNC_ID)?
        .ok_or_else(|| RootedError::host("AsyncResource has no async ID"))?;
    let state = node_state(context);
    // Taking a resource's stores removes them, so a repeated destroy releases nothing twice.
    for root in take_context_stores(&state, id) {
        context.release_root(root);
    }
    queue_destroy(context, id)?;
    Ok(receiver)
}

pub(super) fn async_field_key(
    context: &mut NativeContext<'_>,
    name: &str,
) -> Result<RootId, RootedError> {
    if name == LOCAL_ID {
        let data = context.host_function_data()?;
        context.get_named_property_rooted(data, quench_runtime::static_name!("localId"))
    } else {
        Ok(context.string_rooted(name))
    }
}
