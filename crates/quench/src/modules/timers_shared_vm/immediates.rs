//! `setImmediate` and `clearImmediate`: the immediate queue and its guest handles.

use super::*;

fn queued_guest_immediate_id(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<Option<u64>, RootedError> {
    let candidates = node_state(context)
        .borrow()
        .scheduler
        .shared_guest_immediate_handles();
    for (id, candidate) in candidates {
        if context.same_value_rooted(handle, candidate)? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

pub(crate) fn set_immediate(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(callback) = args.first().copied() else {
        return invalid_callback(context, "undefined");
    };
    if !context.is_callable_rooted(callback)? {
        let received = describe_received(context, callback);
        return invalid_callback(context, received);
    }
    let id = node_state(context)
        .borrow_mut()
        .scheduler
        .reserve_shared_immediate_id()
        .ok_or_else(|| RootedError::host("shared Immediate identifier space exhausted"))?;
    let api = timer_handle_api(context)?;
    let handle = context.object_rooted()?;
    let async_id = init_immediate_handle(context, api, handle)?;
    queue_immediate(context, id, callback, args, handle, async_id)?;
    Ok(handle)
}

/// How a non-callable `setImmediate` callback is described in its error message.
fn describe_received(context: &NativeContext<'_>, callback: RootId) -> &'static str {
    context.rooted_value(callback).map_or("undefined", |value| {
        if value.is_undefined() {
            "undefined"
        } else if value.is_null() {
            "null"
        } else if value.as_number().is_some() {
            "a number"
        } else if value.as_bool().is_some() {
            "a boolean"
        } else {
            "an instance of Object"
        }
    })
}

/// Marks a new `Immediate` object live, binds its prototype and reference state, and emits
/// its `init` hook. Returns its async identity.
fn init_immediate_handle(
    context: &mut NativeContext<'_>,
    api: TimerHandleApi,
    handle: RootId,
) -> Result<u64, RootedError> {
    let live = context.boolean(false);
    install(context, handle, TIMER_DESTROYED, live)?;
    if !context.set_prototype_rooted(handle, api.immediate_prototype)? {
        return Err(RootedError::host("cannot install Immediate prototype"));
    }
    let refed = context.boolean(true);
    if !context.define_data_property_rooted(handle, api.refed_key, refed, true, false, true)? {
        return Err(RootedError::host(
            "cannot initialize Immediate reference state",
        ));
    }
    let async_id = crate::modules::async_hooks_shared_vm::create_context(&node_state(context));
    let async_value = context.number(async_id as f64);
    context.define_data_property_rooted(handle, api.async_id_key, async_value, true, true, true)?;
    crate::modules::async_hooks_shared_vm::emit_init(context, handle, "Immediate", async_id)?;
    Ok(async_id)
}

/// Queues the guest callback of an `Immediate`; its arguments follow the callback.
fn queue_immediate(
    context: &mut NativeContext<'_>,
    id: u64,
    callback: RootId,
    args: &[RootId],
    handle: RootId,
    async_id: u64,
) -> Result<(), RootedError> {
    let callback = context.retain(callback)?;
    let receiver = context.retain(handle)?;
    let args = args[1..]
        .iter()
        .copied()
        .map(|argument| context.retain(argument))
        .collect::<Result<Vec<_>, _>>()?;
    node_state(context)
        .borrow_mut()
        .scheduler
        .queue_shared_immediate(
            id,
            crate::modules::shared_event_loop::SharedImmediateOwner::Guest,
            SharedCallback {
                execution: Some(crate::modules::shared_event_loop::CallbackExecution {
                    lifetime: crate::modules::shared_event_loop::CallbackLifetime::Operation,
                    optional_callback: None,
                    id: async_id,
                    resource: context.retain(handle)?,
                }),
                callback,
                receiver,
                args,
            },
        );
    Ok(())
}

pub(crate) fn clear_immediate(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(handle) = args.first().copied() else {
        return Ok(context.undefined());
    };
    let id = queued_guest_immediate_id(context, handle)?;
    if let Some(id) = id {
        let destroyed = context.boolean(true);
        install(context, handle, TIMER_DESTROYED, destroyed)?;
        let api = timer_handle_api(context)?;
        let refed = context.get_property_rooted(handle, api.refed_key)?;
        let was_refed = context.truthy_rooted(refed)?;
        let immediate = node_state(context)
            .borrow_mut()
            .scheduler
            .cancel_shared_guest_immediate(id);
        if let Some(immediate) = immediate {
            if was_refed {
                node_state(context)
                    .borrow_mut()
                    .scheduler
                    .transition_shared_immediate_ref(false);
            }
            release_callback(context, immediate.callback)?;
            let settled = context.null();
            if !context.set_property_rooted(handle, api.refed_key, settled, handle)? {
                let error = context.type_error_rooted("Cannot settle Immediate reference state")?;
                return Err(context.throw(error));
            }
        }
    }
    Ok(context.undefined())
}
