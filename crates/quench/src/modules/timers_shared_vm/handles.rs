//! Timer and immediate handle objects: references, the shared `Timeout` and `Immediate` prototypes and cancellation.

use super::*;
use crate::host::shared_vm::{marked_operation, MarkedOperation};
use quench_runtime::HostFunctionId;

#[derive(Clone, Copy, PartialEq, Eq)] // AUDIT(TOD-2543 #39) open work order (do it, then delete this comment; never delete it unfixed): the scheduler owns ref state as Rust data; derive the JS refed property from it and delete the read-back via api.refed_key.
enum HandleRefState {
    Refed,
    Unrefed,
    Settled,
}

impl HandleRefState {
    fn from_rooted(context: &NativeContext<'_>, value: RootId) -> Self {
        context
            .rooted_value(value)
            .and_then(|value| value.as_bool())
            .map_or(Self::Settled, |refed| {
                if refed {
                    Self::Refed
                } else {
                    Self::Unrefed
                }
            })
    }

    fn transition(self, refed: bool) -> Option<bool> {
        match (self, refed) {
            (Self::Unrefed, true) => Some(true),
            (Self::Refed, false) => Some(false),
            _ => None,
        }
    }
}

pub(crate) fn timer_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_timer_ref(context, receiver, true, TimerHandleKind::Timeout)
}

pub(crate) fn timer_unref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_timer_ref(context, receiver, false, TimerHandleKind::Timeout)
}

pub(crate) fn immediate_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_timer_ref(context, receiver, true, TimerHandleKind::Immediate)
}

pub(crate) fn immediate_unref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_timer_ref(context, receiver, false, TimerHandleKind::Immediate)
}

#[derive(Clone, Copy)]
enum TimerHandleKind {
    Timeout,
    Immediate,
}

fn set_timer_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    refed: bool,
    kind: TimerHandleKind,
) -> Result<RootId, RootedError> {
    let api = timer_handle_api(context)?;
    let current = context.get_property_rooted(receiver, api.refed_key)?;
    let current = HandleRefState::from_rooted(context, current); // AUDIT(TOD-2543 #39) open work order (do it, then delete this comment; never delete it unfixed): read the current ref state from the scheduler's record, not from the JS property.
    let Some(next_refed) = current.transition(refed) else {
        return Ok(receiver);
    };

    let timer = match kind {
        TimerHandleKind::Timeout => timer_id(context, receiver)?,
        TimerHandleKind::Immediate => None,
    };
    let value = context.boolean(next_refed);
    if !context.set_property_rooted(receiver, api.refed_key, value, receiver)? {
        let error = context.type_error_rooted("Cannot update timer handle reference state")?;
        return Err(context.throw(error));
    }
    let shared_state = node_state(context);
    let mut state = shared_state.borrow_mut();
    match kind {
        TimerHandleKind::Timeout => {
            if let Some(id) = timer {
                state.scheduler.set_shared_timer_ref(id, next_refed);
            }
        }
        TimerHandleKind::Immediate => {
            state.scheduler.transition_shared_immediate_ref(next_refed);
        }
    }
    Ok(receiver)
}

/// `hasRef()` of a timer or an immediate handle.
pub(crate) fn handle_has_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let api = timer_handle_api(context)?;
    let refed = context.get_property_rooted(receiver, api.refed_key)?;
    let refed = context.truthy_rooted(refed)?;
    Ok(context.boolean(refed))
}

pub(crate) fn timer_handle_api(
    context: &mut NativeContext<'_>,
) -> Result<TimerHandleApi, RootedError> {
    if let Some(api) = node_state(context).borrow().timer_handle_api {
        return Ok(api);
    }
    // Built on first timer use, with the startup intrinsics in place, so the captured
    // Reflect and String are the originals whatever a script has done to them.
    let api = context.with_startup_intrinsics(build_timer_handle_api)?;
    node_state(context).borrow_mut().timer_handle_api = Some(api);
    Ok(api)
}

fn build_timer_handle_api(context: &mut NativeContext<'_>) -> Result<TimerHandleApi, RootedError> {
    let refed_key = context.symbol_rooted(Some(TIMER_REFED));
    let async_id_key = context.symbol_rooted(Some("asyncId"));
    let primitive_key = context.symbol_rooted(Some("kHasPrimitive"));
    // This is Node's primitive alias registry, not an activity projection.
    let primitive_registry = context.null_object_rooted()?;
    let primitive_cleanup =
        context.host_function(crate::host::shared_vm::operation!("timerPrimitiveCleanup"))?;
    let global = context.global_root()?;
    let reflect = get(context, global, "Reflect")?;
    let delete_property = get(context, reflect, "deleteProperty")?;
    let number_string = get(context, global, "String")?;
    let apply = get(context, reflect, "apply")?;
    let timer_callback =
        context.host_function(crate::host::shared_vm::operation!("timerInvoke"))?;
    let repeat_delay =
        context.host_function(crate::host::shared_vm::operation!("timerRepeatDelay"))?;
    let binding = context.object_rooted()?;
    install_libuv_clock(context, binding)?;
    let (timeout_prototype, immediate_prototype) = timer_handle_prototypes(context)?;
    let api = TimerHandleApi {
        refed_key: context.retain(refed_key)?,
        async_id_key: context.retain(async_id_key)?,
        primitive_key: context.retain(primitive_key)?,
        primitive_registry: context.retain(primitive_registry)?,
        primitive_cleanup: context.retain(primitive_cleanup)?,
        delete_property: context.retain(delete_property)?,
        number_string: context.retain(number_string)?,
        timer_callback: context.retain(timer_callback)?,
        repeat_delay: context.retain(repeat_delay)?,
        apply: context.retain(apply)?,
        binding: context.retain(binding)?,
        timeout_prototype: context.retain(timeout_prototype)?,
        immediate_prototype: context.retain(immediate_prototype)?,
    };
    Ok(api)
}

/// The `getLibuvNow` binding: the host's monotonic clock, named like Node's.
fn install_libuv_clock(
    context: &mut NativeContext<'_>,
    binding: RootId,
) -> Result<(), RootedError> {
    let clock = context.host_function(crate::host::shared_vm::operation!("timerLibuvNow"))?;
    let name = context.string_rooted("name");
    let value = context.string_rooted("getLibuvNow");
    context.define_data_property_rooted(clock, name, value, false, false, true)?;
    install(context, binding, "getLibuvNow", clock)
}

/// The `Timeout` and `Immediate` prototypes, in that order.
fn timer_handle_prototypes(
    context: &mut NativeContext<'_>,
) -> Result<(RootId, RootId), RootedError> {
    let timeout = timer_handle_prototype(
        context,
        "Timeout",
        crate::host::shared_vm::operation!("timerHasRef"),
    )?;
    let immediate = timer_handle_prototype(
        context,
        "Immediate",
        crate::host::shared_vm::operation!("immediateHasRef"),
    )?;
    Ok((timeout, immediate))
}

fn timer_handle_prototype(
    context: &mut NativeContext<'_>,
    owner: &str,
    has_ref_operation: HostFunctionId,
) -> Result<RootId, RootedError> {
    // The handle classes' constructors were JavaScript (decision 38); their prototypes
    // carry the Rust-backed methods.
    let prototype = context.object_rooted()?;
    let (ref_operation, unref_operation) = ref_operations(owner)?;
    for (name, operation) in [("ref", ref_operation), ("unref", unref_operation)]
        .into_iter()
        .chain((owner == "Timeout").then_some((
            "refresh",
            crate::host::shared_vm::operation!("timerRefresh"),
        )))
    {
        install_method(context, prototype, owner, name, operation)?;
    }
    install_method(context, prototype, owner, "hasRef", has_ref_operation)?;
    install_symbol_methods(context, prototype, owner)?;
    if owner == "Timeout" {
        let method = context
            .host_function_named(crate::host::shared_vm::operation!("timerClose"), "close")?;
        install(context, prototype, "close", method)?;
    }
    Ok(prototype)
}

/// The `ref` and `unref` operations of a handle kind.
fn ref_operations(owner: &str) -> Result<(HostFunctionId, HostFunctionId), RootedError> {
    match owner {
        "Timeout" => Ok((
            crate::host::shared_vm::operation!("timerRef"),
            crate::host::shared_vm::operation!("timerUnref"),
        )),
        "Immediate" => Ok((
            crate::host::shared_vm::operation!("immediateRef"),
            crate::host::shared_vm::operation!("immediateUnref"),
        )),
        _ => Err(RootedError::host("unknown timer handle kind")),
    }
}

/// Installs a method on a handle prototype, named after its property.
fn install_method(
    context: &mut NativeContext<'_>,
    prototype: RootId,
    owner: &str,
    name: &str,
    operation: HostFunctionId,
) -> Result<(), RootedError> {
    let method = context.host_function(operation)?;
    let key = context.string_rooted(name);
    if !context.define_data_property_rooted(prototype, key, method, true, false, true)? {
        return Err(RootedError::host(format!(
            "cannot install {owner}.prototype.{name}"
        )));
    }
    let function_name = context.string_rooted("name");
    let function_value = context.string_rooted(name);
    if !context.define_data_property_rooted(
        method,
        function_name,
        function_value,
        false,
        false,
        true,
    )? {
        return Err(RootedError::host(format!(
            "cannot name {owner}.prototype.{name}"
        )));
    }
    Ok(())
}

/// `[Symbol.dispose]` on both handle kinds, and `[Symbol.toPrimitive]` on timeouts.
fn install_symbol_methods(
    context: &mut NativeContext<'_>,
    prototype: RootId,
    owner: &str,
) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let symbol = get(context, global, "Symbol")?;
    let dispose = get(context, symbol, "dispose")?;
    let to_primitive = get(context, symbol, "toPrimitive")?;
    let methods: &[(RootId, &str, MarkedOperation)] = if owner == "Timeout" {
        &[
            (
                dispose,
                "[Symbol.dispose]",
                marked_operation!("timerDispose"),
            ),
            (
                to_primitive,
                "[Symbol.toPrimitive]",
                marked_operation!("timerToPrimitive"),
            ),
        ]
    } else {
        &[(
            dispose,
            "[Symbol.dispose]",
            marked_operation!("immediateDispose"),
        )]
    };
    for &(key, name, operation) in methods {
        let method = context.host_function_named(operation.id(), name)?;
        context.define_data_property_rooted(prototype, key, method, true, true, true)?;
    }
    Ok(())
}

pub(super) fn timer_id(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<Option<u64>, RootedError> {
    let key = context.string_rooted(TIMER_ID);
    let value = context.get_property_rooted(handle, key)?;
    let value = context.string_text(value)?;
    Ok(value.and_then(|value| value.parse::<u64>().ok()))
}

pub(crate) fn clear_timer(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(handle) = args.first().copied() else {
        return Ok(context.undefined());
    };
    let Some(handle) = timer_handle_of(context, handle)? else {
        return Ok(context.undefined());
    };
    if let Some(id) = timer_id(context, handle)? {
        cancel_timer(context, handle, id)?;
    }
    Ok(context.undefined())
}

/// The handle a `clearTimeout` argument names. `None` when it names nothing: `null`,
/// `undefined`, or a primitive alias whose timer is gone.
fn timer_handle_of(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<Option<RootId>, RootedError> {
    if context
        .rooted_value(handle)
        .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        return Ok(None);
    }
    let is_primitive_alias = context
        .rooted_value(handle)
        .is_some_and(|value| value.as_number().is_some())
        || context.string_text(handle)?.is_some();
    if !is_primitive_alias {
        return Ok(Some(handle));
    }
    let api = timer_handle_api(context)?;
    let handle = context.get_property_rooted(api.primitive_registry, handle)?;
    if context
        .rooted_value(handle)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    Ok(Some(handle))
}

/// Cancels a queued timer: its callback is released and its handle marked destroyed.
fn cancel_timer(
    context: &mut NativeContext<'_>,
    handle: RootId,
    id: u64,
) -> Result<(), RootedError> {
    let cancelled = context.null();
    install(context, handle, TIMER_CALLBACK, cancelled)?;
    let destroyed = context.boolean(true);
    install(context, handle, TIMER_DESTROYED, destroyed)?;
    let undefined = context.undefined();
    primitive_cleanup(context, undefined, &[handle])?;
    let callback = node_state(context)
        .borrow_mut()
        .scheduler
        .cancel_shared_timer(id);
    if let Some(callback) = callback {
        release_callback(context, callback)?;
    }
    let inactive = context.number(-1.0);
    install(context, handle, TIMER_DELAY, inactive)
}

pub(crate) fn active_resources(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (timers, immediates) = node_state(context)
        .borrow()
        .scheduler
        .shared_active_timer_counts();
    let mut resources = Vec::with_capacity(timers + immediates);
    for (name, count) in [("Timeout", timers), ("Immediate", immediates)] {
        for _ in 0..count {
            resources.push(context.string_rooted(name));
        }
    }
    context.array_rooted(&resources)
}

/// `Timeout.prototype[Symbol.dispose]`.
pub(crate) fn timer_dispose(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    clear_timer(context, receiver, &[receiver])
}
/// `Immediate.prototype[Symbol.dispose]`.
pub(crate) fn immediate_dispose(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    clear_immediate(context, receiver, &[receiver])
}
/// `Timeout.prototype.close`: clears the timer and returns it.
pub(crate) fn timer_close(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    clear_timer(context, receiver, &[receiver])?;
    Ok(receiver)
}
