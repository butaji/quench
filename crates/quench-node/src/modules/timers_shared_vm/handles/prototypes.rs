//! Building the shared `Timeout` and `Immediate` prototypes and the timer handle API.

use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::plain_method_keyed;
use quench_runtime::HostFunctionId;

pub(super) fn build_timer_handle_api(
    context: &mut NativeContext<'_>,
) -> Result<TimerHandleApi, RootedError> {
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
    let name = [Member::Data(
        Key::Name("name"),
        DataValue::Text("getLibuvNow"),
    )];
    install_members(context, clock, &name, Attrs::CONFIGURABLE, &[])?;
    let getter = [Member::Data(
        Key::Name("getLibuvNow"),
        DataValue::Capture(0),
    )];
    install_members(context, binding, &getter, Attrs::ENUMERABLE, &[clock])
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
        install_method(context, prototype, name, operation)?;
    }
    install_method(context, prototype, "hasRef", has_ref_operation)?;
    install_symbol_methods(context, prototype, owner)?;
    if owner == "Timeout" {
        let close = [Member::Method(Method::named(
            "close",
            marked_operation!("timerClose"),
            MethodData::Plain,
        ))];
        install_members(context, prototype, &close, Attrs::ENUMERABLE, &[])?;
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
    name: &'static str,
    operation: HostFunctionId,
) -> Result<(), RootedError> {
    let method = context.host_function(operation)?;
    let members = [Member::Data(Key::Name(name), DataValue::Capture(0))];
    install_members(context, prototype, &members, Attrs::HIDDEN, &[method])?;
    let function_name = [Member::Data(Key::Name("name"), DataValue::Text(name))];
    install_members(context, method, &function_name, Attrs::CONFIGURABLE, &[])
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
    let members = if owner == "Timeout" {
        vec![
            plain_method_keyed(
                Key::Rooted(dispose),
                marked_operation!("timerDispose"),
                FunctionName::Exact("[Symbol.dispose]"),
            ),
            plain_method_keyed(
                Key::Rooted(to_primitive),
                marked_operation!("timerToPrimitive"),
                FunctionName::Exact("[Symbol.toPrimitive]"),
            ),
        ]
    } else {
        vec![plain_method_keyed(
            Key::Rooted(dispose),
            marked_operation!("immediateDispose"),
            FunctionName::Exact("[Symbol.dispose]"),
        )]
    };
    install_members(context, prototype, &members, Attrs::ENUMERABLE, &[])
}
