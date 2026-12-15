//! Timeout callback invocation, repeat delay and `refresh` of a live timer.

use super::*;
use quench_runtime::NativeArithmetic;
use std::time::Duration;

pub(crate) fn invoke_timeout(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = get(context, receiver, TIMER_CALLBACK)?;
    if !context.truthy_rooted(callback)? {
        let undefined = context.undefined();
        return clear_timer(context, undefined, &[receiver]);
    }
    let repeat = get(context, receiver, TIMER_REPEAT)?;
    if context.truthy_rooted(repeat)? {
        if let Some(id) = timer_id(context, receiver)? {
            node_state(context)
                .borrow_mut()
                .scheduler
                .begin_shared_timer_repeat(id);
        }
    }
    let args = get(context, receiver, TIMER_ARGS)?;
    let callback = get(context, receiver, TIMER_CALLBACK)?;
    if context
        .rooted_value(args)
        .is_some_and(|value| value.is_undefined())
    {
        context.call_rooted(callback, receiver, &[])
    } else {
        let api = timer_handle_api(context)?;
        let undefined = context.undefined();
        context.call_rooted(api.apply, undefined, &[callback, receiver, args])
    }
}

pub(crate) fn repeat_delay(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let repeat = get(context, receiver, TIMER_REPEAT)?;
    if context.truthy_rooted(repeat)? {
        let delay = get(context, receiver, TIMER_DELAY)?;
        let inactive = context.number(-1.0);
        if !context.same_value_rooted(delay, inactive)? {
            let repeat = get(context, receiver, TIMER_REPEAT)?;
            install_members(
                context,
                receiver,
                &[Member::Data(Key::Name(TIMER_DELAY), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[repeat],
            )?;
            let delay = get(context, receiver, TIMER_DELAY)?;
            let one = context.number(1.0);
            return context.arithmetic_rooted(NativeArithmetic::Multiply, delay, one);
        }
    }
    let destroyed = get(context, receiver, TIMER_DESTROYED)?;
    if context.truthy_rooted(destroyed)? {
        let undefined = context.undefined();
        install_members(
            context,
            receiver,
            &[Member::Data(
                Key::Name(TIMER_CALLBACK),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[undefined],
        )?;
        install_members(
            context,
            receiver,
            &[Member::Data(Key::Name(TIMER_ARGS), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[undefined],
        )?;
    }
    Ok(context.undefined())
}

pub(crate) fn refresh(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let api = timer_handle_api(context)?;
    let Some(delay) = refresh_delay(context, receiver)? else {
        return Ok(receiver);
    };
    let Some(id) = timer_id(context, receiver)? else {
        return Ok(receiver);
    };
    let existing = node_state(context)
        .borrow_mut()
        .scheduler
        .refresh_shared_timer(id, delay);
    let execution_id = refreshed_async_id(context, api, receiver)?;
    requeue_if_new(context, api, receiver, id, delay, existing, execution_id)?;
    Ok(receiver)
}

/// The new delay of a refreshed timer, or `None` when its delay is absent or unusable.
fn refresh_delay(
    context: &mut NativeContext<'_>,
    receiver: RootId,
) -> Result<Option<Duration>, RootedError> {
    let msecs = get(context, receiver, TIMER_DELAY)?;
    let zero = context.number(0.0);
    if context.greater_than_rooted(zero, msecs)?
        || context
            .rooted_value(msecs)
            .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    let one = context.number(1.0);
    let numeric = context.arithmetic_rooted(NativeArithmetic::Multiply, msecs, one)?;
    let milliseconds = context
        .rooted_value(numeric)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0);
    Ok(Some(Duration::from_millis(
        milliseconds.max(0.0).trunc() as u64
    )))
}

/// The async identity a refreshed timer runs under, initializing a destroyed or
/// identity-less timer first. `None` when the timer keeps no identity.
fn refreshed_async_id(
    context: &mut NativeContext<'_>,
    api: TimerHandleApi,
    receiver: RootId,
) -> Result<Option<u64>, RootedError> {
    let destroyed = get(context, receiver, TIMER_DESTROYED)?;
    if context.truthy_rooted(destroyed)? {
        return initialize_refreshed_timer(context, api, receiver).map(Some);
    }
    let async_id = context.get_property_rooted(receiver, api.async_id_key)?;
    let execution_id = context
        .rooted_value(async_id)
        .and_then(|value| value.as_number())
        .map(|id| id as u64);
    if !context.truthy_rooted(async_id)? {
        return initialize_refreshed_timer(context, api, receiver).map(Some);
    }
    Ok(execution_id)
}

fn initialize_refreshed_timer(
    context: &mut NativeContext<'_>,
    api: TimerHandleApi,
    receiver: RootId,
) -> Result<u64, RootedError> {
    let live = context.boolean(false);
    install_members(
        context,
        receiver,
        &[Member::Data(
            Key::Name(TIMER_DESTROYED),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[live],
    )?;
    let async_id = crate::modules::async_hooks_shared_vm::create_context(&node_state(context));
    let value = context.number(async_id as f64);
    context.set_property_rooted(receiver, api.async_id_key, value, receiver)?;
    crate::modules::async_hooks_shared_vm::emit_init(context, receiver, "Timeout", async_id)?;
    Ok(async_id)
}

/// A timer that was not queued (it fired or was cancelled) is queued again with its new delay.
fn requeue_if_new(
    context: &mut NativeContext<'_>,
    api: TimerHandleApi,
    receiver: RootId,
    id: u64,
    delay: Duration,
    existing: bool,
    execution_id: Option<u64>,
) -> Result<(), RootedError> {
    if existing {
        return Ok(());
    }
    // The slot can have an observable getter/setter. Retain the identity
    // from the required read or initialization; do not read it again.
    let async_id = execution_id.ok_or_else(|| RootedError::host("timer async identity"))?;
    let callback = SharedCallback {
        execution: Some(crate::modules::shared_event_loop::CallbackExecution {
            lifetime: crate::modules::shared_event_loop::CallbackLifetime::Operation,
            optional_callback: None,
            id: async_id,
            resource: context.retain(receiver)?,
        }),
        callback: context.retain(api.timer_callback)?,
        receiver: context.retain(receiver)?,
        args: Vec::new(),
    };
    // Read after the init hook, as the timer's state stands when it is queued again.
    let refed = node_state(context)
        .borrow()
        .timer_handles
        .has_ref(HandleKind::Timeout, id);
    node_state(context)
        .borrow_mut()
        .scheduler
        .queue_shared_timer(id, delay, None, refed, callback);
    Ok(())
}
