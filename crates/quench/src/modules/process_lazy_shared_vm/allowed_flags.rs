//! `process.allowedNodeEnvironmentFlags`: the frozen flag set that answers for Node's flags, its
//! read-only overrides, and the accessor that first replaces itself with the set.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// `process.allowedNodeEnvironmentFlags`'s class prototype methods, each with its operation.
const FLAG_SET_MEMBERS: &[(&str, MarkedOperation)] = &[
    ("add", marked_operation!("processFlagsAdd")),
    ("delete", marked_operation!("processFlagsDelete")),
    ("clear", marked_operation!("processFlagsClear")),
    ("has", marked_operation!("processFlagsHas")),
    ("entries", marked_operation!("processFlagsEntries")),
    ("forEach", marked_operation!("processFlagsForEach")),
];
const FLAG_SET_CLASS: &str = "NodeEnvironmentFlagsSet";
const FLAG_SET_CACHE: &str = "\0native:allowed-node-environment-flags";

/// `allowedNodeEnvironmentFlags`'s getter: the flag set, after which the property is a
/// plain data property holding it.
pub(crate) fn allowed_flags_get(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let flags =
        crate::host::shared_vm::commonjs::cached_native_binding(c, FLAG_SET_CACHE, flag_set)?;
    let process = process(c)?;
    let key = c.string_rooted(ALLOWED_FLAGS);
    install_members(
        c,
        process,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[flags],
    )?;
    Ok(flags)
}

/// `allowedNodeEnvironmentFlags`'s setter: the receiver's property becomes `value`.
pub(crate) fn allowed_flags_set(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let key = c.string_rooted(ALLOWED_FLAGS);
    install_members(
        c,
        this,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    Ok(c.undefined())
}

/// The frozen `NodeEnvironmentFlagsSet`: an empty `Set` whose read-only overrides answer
/// for Node's flags (`process_surface::NODE_FLAGS`), held by an inner `Set`.
fn flag_set(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let set = intrinsic(c, "Set", None)?;
    let set_prototype = get(c, set, "prototype")?;
    let inner = inner_flag_set(c, set)?;
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("processConstructor"),
        FLAG_SET_CLASS,
    )?;
    c.set_prototype_rooted(class, set)?;
    let prototype = get(c, class, "prototype")?;
    c.set_prototype_rooted(prototype, set_prototype)?;
    define_flag_set_methods(c, prototype, inner)?;
    define_flag_set_size_and_iterators(c, prototype, inner)?;
    let instance = c.construct_rooted(set, class, &[])?;
    freeze_flag_set(c, &[class, prototype, instance])?;
    Ok(instance)
}

/// The inner `Set` that holds Node's flags.
fn inner_flag_set(c: &mut Context<'_>, set: RootId) -> Result<RootId, RootedError> {
    let flags = crate::modules::process_surface::NODE_FLAGS
        .iter()
        .map(|flag| c.string_rooted(flag))
        .collect::<Vec<_>>();
    let flags = c.array_rooted(&flags)?;
    c.construct_rooted(set, set, &[flags])
}

/// The `FLAG_SET_MEMBERS` methods, each bound to the inner set.
fn define_flag_set_methods(
    c: &mut Context<'_>,
    prototype: RootId,
    inner: RootId,
) -> Result<(), RootedError> {
    for &(name, operation_name) in FLAG_SET_MEMBERS {
        let function = c.host_function_named_with_data(operation_name.id(), name, inner)?;
        let key = c.string_rooted(name);
        install_members(
            c,
            prototype,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::HIDDEN,
            &[function],
        )?;
    }
    Ok(())
}

/// The `size` accessor and the iteration methods (`values`, `keys`, `Symbol.iterator`).
fn define_flag_set_size_and_iterators(
    c: &mut Context<'_>,
    prototype: RootId,
    inner: RootId,
) -> Result<(), RootedError> {
    let size = c.host_function_named(
        crate::host::shared_vm::operation!("processFlagsSize"),
        "get size",
    )?;
    let key = c.string_rooted("size");
    let undefined = c.undefined();
    install_members(
        c,
        prototype,
        &[Member::AccessorValues {
            key: Key::Rooted(key),
            get: Some(0),
            set: Some(1),
        }],
        Attrs::CONFIGURABLE,
        &[size, undefined],
    )?;
    let values = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("processFlagsValues"),
        "values",
        inner,
    )?;
    let symbol = intrinsic(c, "Symbol", None)?;
    let iterator = get(c, symbol, "iterator")?;
    for key in ["values", "keys"]
        .map(|name| c.string_rooted(name))
        .into_iter()
        .chain([iterator])
    {
        install_members(
            c,
            prototype,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::HIDDEN,
            &[values],
        )?;
    }
    Ok(())
}

/// Freezes the class, its prototype and the instance, as Node's set is frozen.
fn freeze_flag_set(c: &mut Context<'_>, values: &[RootId]) -> Result<(), RootedError> {
    let freeze = intrinsic(c, "Object", None)?;
    let freeze = get(c, freeze, "freeze")?;
    let object = intrinsic(c, "Object", None)?;
    for &value in values {
        c.call_rooted(freeze, object, &[value])?;
    }
    Ok(())
}

pub(crate) fn flags_add(
    _: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(this)
}

pub(crate) fn flags_delete(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.boolean(false))
}

pub(crate) fn flags_clear(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

/// Whether `flag` names one of Node's flags, with or without its leading dashes, with
/// underscores for dashes, and, with dashes, with a value after `=`.
fn allows_flag(flag: &str) -> bool {
    let flag = flag.replace('_', "-");
    let flags = crate::modules::process_surface::NODE_FLAGS;
    if flag.starts_with('-') {
        let name = flag.split_once('=').map_or(flag.as_str(), |(name, _)| name);
        flags.contains(&name)
    } else {
        flags.iter().any(|known| {
            known.strip_prefix("--").or_else(|| known.strip_prefix('-')) == Some(flag.as_str())
        })
    }
}

pub(crate) fn flags_has(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let flag = arg(c, args, 0);
    let allowed = c.string_text(flag)?.is_some_and(|flag| allows_flag(&flag));
    Ok(c.boolean(allowed))
}

fn inner_iterator(c: &mut Context<'_>, member: &str) -> Result<RootId, RootedError> {
    let inner = c.host_function_data()?;
    let method = intrinsic(c, "Set", Some(member))?;
    c.call_rooted(method, inner, &[])
}

pub(crate) fn flags_entries(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    inner_iterator(c, "entries")
}

pub(crate) fn flags_values(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    inner_iterator(c, "values")
}

/// `forEach(callback, thisArg)`: `callback(flag, flag, set)` for each flag.
pub(crate) fn flags_for_each(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = arg(c, args, 0);
    let receiver = arg(c, args, 1);
    for flag in crate::modules::process_surface::NODE_FLAGS {
        let flag = c.string_rooted(flag);
        c.call_rooted(callback, receiver, &[flag, flag, this])?;
    }
    Ok(c.undefined())
}

pub(crate) fn flags_size(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.number(crate::modules::process_surface::NODE_FLAGS.len() as f64))
}
