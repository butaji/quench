//! The public `AsyncResource` class methods and the functions bound to a resource.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;
use crate::modules::async_hooks_shared_vm::{
    emit_destroy, enter_async_scope, exit_async_scope, initialize_resource, ASYNC_ID,
    MANUAL_DESTROY, TRIGGER_ID,
};
use crate::modules::host_members::leading;

pub(crate) fn resource(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "AsyncResource", None)?;
    initialize_resource(c, this, args)?;
    let manual = get(c, this, MANUAL_DESTROY)?;
    if !c.truthy_rooted(manual)? {
        let data = c.host_function_data()?;
        let registry = get(c, data, "finalizer")?;
        let id = get(c, this, ASYNC_ID)?;
        call_method(c, registry, "register", &[this, id, this])?;
    }
    Ok(this)
}
pub(crate) fn resource_run(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let ([function, receiver], function_args) = leading(c, args);
    validate_function(c, function, "fn")?;
    enter_async_scope(c, this, &[function])?;
    let result = c.call_rooted(function, receiver, function_args);
    exit_async_scope(c, this, &[])?;
    result
}
pub(crate) fn resource_id(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    get(c, this, ASYNC_ID)
}
pub(crate) fn resource_trigger(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    get(c, this, TRIGGER_ID)
}
pub(crate) fn resource_destroy(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let registry = get(c, data, "finalizer")?;
    call_method(c, registry, "unregister", &[this])?;
    emit_destroy(c, this, &[])
}
pub(crate) fn resource_finalize(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = arg(c, args, 0);
    let resource = c.object_rooted()?;
    put(c, resource, ASYNC_ID, id)?;
    emit_destroy(c, resource, &[])?;
    Ok(c.undefined())
}
pub(crate) fn resource_bind(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let function = arg(c, args, 0);
    validate_function(c, function, "fn")?;
    let receiver = arg(c, args, 1);
    let bound_data = c.record_rooted(
        false,
        &["resource", "function", "receiver"],
        &[this, function, receiver],
    )?;
    let dynamic = c.rooted_value(receiver).is_some_and(|v| v.is_undefined());
    let (op, name) = if dynamic {
        (
            crate::host::shared_vm::operation!("asyncBoundDynamic"),
            "bound",
        )
    } else {
        let scope = get(c, this, "runInAsyncScope")?;
        put(c, bound_data, "scope", scope)?;
        (
            crate::host::shared_vm::operation!("asyncBoundFixed"),
            "bound runInAsyncScope",
        )
    };
    let bound = c.host_function_named_with_data(op, name, bound_data)?;
    let length = get(c, function, "length")?;
    install_members(
        c,
        bound,
        &[
            Member::Data(Key::Name("length"), DataValue::Capture(0)),
        ],
        Attrs::CONFIGURABLE,
        &[length],
    )?;
    Ok(bound)
}
pub(crate) fn bound_dynamic(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let resource = get(c, data, "resource")?;
    let function = get(c, data, "function")?;
    let mut parameters = vec![function, this];
    parameters.extend_from_slice(args);
    call_method(c, resource, "runInAsyncScope", &parameters)
}
pub(crate) fn bound_fixed(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let resource = get(c, data, "resource")?;
    let function = get(c, data, "function")?;
    let receiver = get(c, data, "receiver")?;
    let scope = get(c, data, "scope")?;
    let mut parameters = vec![function, receiver];
    parameters.extend_from_slice(args);
    c.call_rooted(scope, resource, &parameters)
}
pub(crate) fn resource_static_bind(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let ([function, mut kind, receiver], _) = leading(c, args);
    if !c.truthy_rooted(kind)? {
        kind = get(c, function, "name")?;
    }
    if !c.truthy_rooted(kind)? {
        kind = c.string_rooted("bound-anonymous-fn");
    }
    let data = c.host_function_data()?;
    let constructor = get(c, data, "AsyncResource")?;
    let resource = c.construct_rooted(constructor, constructor, &[kind])?;
    call_method(c, resource, "bind", &[function, receiver])
}
