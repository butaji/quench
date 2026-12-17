//! The event group's data object: the symbols, the strict operations and the abort options it
//! holds, installed once when the group initializes.

use super::set_field;
use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{get, Context};
use quench_runtime::{RootId, RootedError};

/// `Symbol.for(description)`: the registry's symbol for `description`.
pub(super) fn registered_symbol(
    context: &mut Context<'_>,
    registry: RootId,
    symbol: RootId,
    description: &str,
) -> Result<RootId, RootedError> {
    let description = context.string_rooted(description);
    context.call_rooted(registry, symbol, &[description])
}

/// `Symbol(description)`: a fresh symbol.
pub(super) fn fresh_symbol(
    context: &mut Context<'_>,
    symbol: RootId,
    description: &str,
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let description = context.string_rooted(description);
    context.call_rooted(symbol, undefined, &[description])
}

/// The data object's symbol keys: the public event symbols, then the private slot symbols.
pub(super) fn install_symbol_fields(
    context: &mut Context<'_>,
    data: RootId,
) -> Result<(), RootedError> {
    for (field, description) in [
        ("captureKey", "kCapture"),
        ("shapeKey", "shapeMode"),
        ("emittingKey", "events.emitting"),
        ("monitorKey", "events.errorMonitor"),
    ] {
        let key = context.symbol_rooted(Some(description));
        set_field(context, data, field, key)?;
    }
    for field in [
        crate::modules::event_target_shared_vm::EVENT_SLOT,
        crate::modules::event_target_shared_vm::TARGET_SLOT,
        crate::modules::event_target_shared_vm::DETAIL_SLOT,
        crate::modules::event_target_shared_vm::LISTENER_HOOK_SLOT,
        crate::modules::abort_controller_shared_vm::SIGNAL_SLOT,
        crate::modules::abort_controller_shared_vm::CONTROLLER_SLOT,
        crate::modules::dom_exception_shared_vm::SLOT,
        crate::modules::emitter_async_resource_shared_vm::RESOURCE_SLOT,
        crate::modules::emitter_async_resource_shared_vm::EMITTER_SLOT,
    ] {
        let key = context.private_symbol_rooted(Some(field));
        set_field(context, data, field, key)?;
    }
    Ok(())
}

/// The data object's strict `assign` and `delete` operations and the `String` constructor.
pub(super) fn install_strict_operations(
    context: &mut Context<'_>,
    global: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let assign = context.host_function_named(operation!("strictAssign"), "assign")?;
    set_field(context, data, "assign", assign)?;
    let delete = context.host_function_named(operation!("strictDelete"), "delete")?;
    set_field(context, data, "delete", delete)?;
    let string = get(context, global, "String")?;
    set_field(context, data, "stringCtor", string)
}

/// The frozen `{ once: true, [resist_key]: true }` options of abort listeners.
pub(super) fn install_abort_listener_options(
    context: &mut Context<'_>,
    global: RootId,
    data: RootId,
    resist_key: RootId,
) -> Result<(), RootedError> {
    let options = context.null_object_rooted()?;
    let yes = context.boolean(true);
    set_field(context, options, "once", yes)?;
    let resist = Member::Data(Key::Rooted(resist_key), DataValue::Capture(0));
    install_members(context, options, &[resist], Attrs::ENUMERABLE, &[yes])?;
    let object = get(context, global, "Object")?;
    let freeze = get(context, object, "freeze")?;
    context.call_rooted(freeze, object, &[options])?;
    set_field(context, data, "abortListenerOptions", options)
}

/// The dispose operation's keys: the `dispose` symbol and the factory that builds disposables.
pub(super) fn install_dispose_fields(
    context: &mut Context<'_>,
    symbol: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let dispose_symbol = get(context, symbol, "dispose")?;
    set_field(context, data, "disposeKey", dispose_symbol)?;
    let dispose_factory = context.host_function(operation!("disposableFactory"))?;
    set_field(context, data, "disposeFactory", dispose_factory)
}
