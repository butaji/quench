//! Initialization of async resources: `emit_init` and the resource constructors.

use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::get;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// Records a timer's async-begin trace event while the `node.async_hooks` category is enabled.
fn trace_timeout_init(state: &RefCell<crate::host::SharedNodeState>, async_id: u64, trigger: i64) {
    let mut shared = state.borrow_mut();
    if shared.modules.trace.category_enabled("node.async_hooks") {
        shared.modules.trace.record(
            "node,node.async_hooks",
            "Timeout",
            crate::modules::trace_state::Phase::AsyncBegin,
            Some(async_id),
            serde_json::json!({ "args": { "triggerAsyncId": trigger } }),
        );
    }
}

/// Notify enabled JavaScript async hooks when the shared timer scheduler
/// creates a Node timer resource. The emitter is installed with the
/// async_hooks module and remains optional for programs that never load it.
pub(crate) fn emit_init(
    context: &mut NativeContext<'_>,
    resource: RootId,
    resource_type: &str,
    async_id: u64,
) -> Result<(), RootedError> {
    let state = node_state(context);
    {
        let mut state = state.borrow_mut();
        let parent = state.async_hooks.default_trigger_async_id();
        state
            .async_hooks
            .context_triggers
            .entry(async_id)
            .or_insert(parent as i64);
    }
    if !crate::modules::async_hook_registry_shared_vm::has_hooks(
        context,
        crate::modules::async_hook_registry_shared_vm::HookKind::Init,
    ) {
        return Ok(());
    }
    let trigger = state.borrow().async_hooks.context_triggers[&async_id];
    if resource_type == "Timeout" {
        trace_timeout_init(&state, async_id, trigger);
    }
    let id = context.number(async_id as f64);
    let trigger = context.number(trigger as f64);
    let kind = context.string_rooted(resource_type);
    crate::modules::async_hook_registry_shared_vm::emit(
        context,
        crate::modules::async_hook_registry_shared_vm::HookKind::Init,
        &[id, kind, trigger, resource],
    )
}

pub(crate) fn execution_id(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let id = visible_async_id(&shared.borrow().async_hooks);
    Ok(context.number(id as f64))
}
pub(crate) fn trigger_id(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let state = shared.borrow();
    let id = visible_async_id(&state.async_hooks);
    let trigger = state
        .async_hooks
        .context_triggers
        .get(&id)
        .copied()
        .unwrap_or_else(|| state.async_hooks.identity.current_trigger_id());
    Ok(context.number(trigger as f64))
}
pub(crate) fn execution_resource(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (api, scoped) = {
        let state = node_state(context);
        let state = state.borrow();
        let hooks = &state.async_hooks;
        let id = hooks.identity.current_async_id();
        (
            hooks.registry.api,
            hooks.scoped_resource.filter(|(owner, _)| *owner == id),
        )
    };
    if let Some((_, resource)) = scoped {
        return Ok(resource);
    }
    let promise = {
        let shared = node_state(context);
        let state = shared.borrow();
        state
            .async_hooks
            .promise_resources
            .get(&visible_async_id(&state.async_hooks))
            .copied()
    };
    if let Some(resource) = promise.and_then(|weak| context.resolve_host_weak_root(weak)) {
        return Ok(resource);
    }
    let api = api.ok_or_else(|| RootedError::host("async resource API missing"))?;
    crate::modules::js::get(context, api, "defaultResource")
}

pub(crate) fn external_init(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let ([resource, kind, id], _) = leading(context, args);
    let kind = context
        .string_text(kind)?
        .ok_or_else(|| RootedError::host("async resource type is not a string"))?;
    let id = if let Some(id) = context.rooted_value(id).and_then(|v| v.as_number()) {
        id as u64
    } else {
        create_context(&node_state(context))
    };
    emit_init(context, resource, &kind, id)?;
    Ok(context.number(id as f64))
}

pub(crate) fn initialize_resource(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let kind = args.first().copied().unwrap_or(undefined);
    let options = args.get(1).copied().unwrap_or(undefined);
    let Some(kind_text) = context.string_text(kind)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context, kind, "type", "string",
        )?);
    };
    let state = node_state(context);
    let identity = state.borrow().async_hooks.identity.clone();
    let parent = identity.store_context();
    let trigger_parent = state.borrow().async_hooks.default_trigger_async_id();
    let (trigger, manual_destroy) = trigger_option(context, options, trigger_parent)?;
    let trigger = checked_trigger(context, trigger)?;
    let id = identity.allocate_async_id();
    set_number(context, receiver, ASYNC_ID, id)?;
    define_resource_fields(context, receiver, kind, trigger, manual_destroy)?;
    {
        let mut state = state.borrow_mut();
        state.async_hooks.context_triggers.insert(id, trigger);
        inherit_stores(&mut state.async_hooks, parent, id);
    }
    check_resource_type(context, &kind_text)?;
    emit_init(context, receiver, &kind_text, id)?;
    Ok(receiver)
}

/// The trigger and the `requireManualDestroy` flag of an `AsyncResource` constructor's options:
/// a bare number is the trigger, and an object supplies both fields.
fn trigger_option(
    context: &mut NativeContext<'_>,
    options: RootId,
    trigger_parent: f64,
) -> Result<(RootId, bool), RootedError> {
    if context
        .rooted_value(options)
        .and_then(|v| v.as_number())
        .is_some()
    {
        return Ok((options, false));
    }
    if context
        .rooted_value(options)
        .is_some_and(|v| v.is_undefined())
    {
        return Ok((context.number(trigger_parent), false));
    }
    let trigger = get(context, options, "triggerAsyncId")?;
    let trigger = if context
        .rooted_value(trigger)
        .is_some_and(|v| v.is_undefined())
    {
        context.number(trigger_parent)
    } else {
        get(context, options, "triggerAsyncId")?
    };
    let manual_destroy_value = get(context, options, "requireManualDestroy")?;
    Ok((trigger, context.truthy_rooted(manual_destroy_value)?))
}

/// The `triggerAsyncId` of a resource: a safe integer, or -1 for no trigger.
fn checked_trigger(context: &mut NativeContext<'_>, trigger: RootId) -> Result<i64, RootedError> {
    let number = context.rooted_value(trigger).and_then(|v| v.as_number());
    let Some(number) = number.filter(|&n| {
        n.is_finite()
            && n.fract() == 0.0
            && (-1.0..=crate::modules::util_shared_vm::MAX_SAFE_INTEGER).contains(&n)
    }) else {
        let received = crate::modules::util_shared_vm::range_error_received(context, trigger)?;
        return Err(throw_plain_coded(
            context,
            ErrorClass::RangeError,
            crate::modules::codes::INVALID_ASYNC_ID,
            &format!("Invalid triggerAsyncId value: {received}"),
        ));
    };
    Ok(number as i64)
}

/// The hidden fields every `AsyncResource` carries: its trigger, manual-destroy flag and type.
fn define_resource_fields(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    kind: RootId,
    trigger: i64,
    manual_destroy: bool,
) -> Result<(), RootedError> {
    let manual_destroy = context.boolean(manual_destroy);
    install_members(
        context,
        receiver,
        &[Member::Data(
            Key::Name(MANUAL_DESTROY),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[manual_destroy],
    )?;
    let trigger_value = context.number(trigger as f64);
    install_members(
        context,
        receiver,
        &[Member::Data(Key::Name(TRIGGER_ID), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[trigger_value],
    )?;
    install_members(
        context,
        receiver,
        &[Member::Data(
            Key::Name(RESOURCE_TYPE),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[kind],
    )?;
    Ok(())
}

/// An async resource's type may be empty only while no `init` hook would observe it.
fn check_resource_type(
    context: &mut NativeContext<'_>,
    kind_text: &str,
) -> Result<(), RootedError> {
    if kind_text.is_empty()
        && crate::modules::async_hook_registry_shared_vm::has_hooks(
            context,
            crate::modules::async_hook_registry_shared_vm::HookKind::Init,
        )
    {
        return Err(throw_plain_coded(
            context,
            ErrorClass::TypeError,
            crate::modules::codes::ASYNC_TYPE,
            "Invalid name for async \"type\": ",
        ));
    }
    Ok(())
}
