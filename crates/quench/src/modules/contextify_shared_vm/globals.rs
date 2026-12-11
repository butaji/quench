//! The sandbox's global forwarding: a context's realm global is kept in step with its
//! sandbox before and after each evaluation, and its global prototype proxies the rest.
use super::*;

/// Run `body` against the context `record` names, with the sandbox's state on its global
/// before and the global's changes on the sandbox after.
pub(crate) fn within(
    c: &mut Context<'_>,
    record: RootId,
    body: impl FnOnce(&mut Context<'_>, RootId) -> Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    let global = get(c, record, record::GLOBAL)?;
    let sandbox = get(c, record, record::SANDBOX)?;
    let contextified = !c.strict_equal_rooted(global, sandbox)?;
    if contextified {
        forward_sandbox(c, record, sandbox, global)?;
    }
    adjust_depth(c, record, 1.0)?;
    let result = body(c, global);
    adjust_depth(c, record, -1.0)?;
    if contextified {
        reflect_globals(c, record, sandbox, global)?;
    }
    result
}

fn adjust_depth(c: &mut Context<'_>, record: RootId, delta: f64) -> Result<(), RootedError> {
    let depth = get(c, record, record::DEPTH)?;
    let depth = c.to_number(depth)? + delta;
    let depth = c.number(depth);
    c.assign_named_property_rooted(record, record::DEPTH, depth)
}

/// The global's new prototype: a proxy over an object inheriting the realm's original
/// prototype, reading names the global lacks from the sandbox.
pub(super) fn sandbox_scope(
    c: &mut Context<'_>,
    record: RootId,
    global: RootId,
) -> Result<RootId, RootedError> {
    let main = c.global_root()?;
    let object = get(c, main, "Object")?;
    let create = get(c, object, "create")?;
    let prototype = c.prototype_rooted(global)?;
    let target = c.call_rooted(create, object, &[prototype])?;
    let handler = c.null_object_rooted()?;
    for (trap, operation) in [
        (
            "get",
            crate::host::shared_vm::operation!("contextifyScopeGet"),
        ),
        (
            "set",
            crate::host::shared_vm::operation!("contextifyScopeSet"),
        ),
        (
            "has",
            crate::host::shared_vm::operation!("contextifyScopeHas"),
        ),
    ] {
        let function = c.host_function_named_with_data(operation, trap, record)?;
        c.assign_named_property_rooted(handler, trap, function)?;
    }
    let proxy = get(c, main, "Proxy")?;
    c.construct_rooted(proxy, proxy, &[target, handler])
}

/// `get(target, key, receiver)`: the sandbox's property, its self-reference read as the
/// global, or the original prototype's.
pub(crate) fn scope_get(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Scope {
        record,
        global,
        sandbox,
    } = scope(c)?;
    let target = arg(c, args, 0);
    let key = arg(c, args, 1);
    let global_has = defined_descriptor(c, global, key)?;
    if !global_has {
        // Guest code deleted a shared global while running; the stale sandbox copy goes too.
        if let Some(shared) = remembered(c, record, key)? {
            let current = c.own_property_descriptor_rooted(sandbox, key)?;
            if defined(c, current) && same_descriptor(c, current, shared)? {
                c.delete_property_rooted(sandbox, key)?;
                forget(c, record, key)?;
            }
        }
    }
    if c.has_property_rooted(sandbox, key)? {
        let value = c.get_property_rooted(sandbox, key)?;
        return Ok(if c.strict_equal_rooted(value, sandbox)? {
            global
        } else {
            value
        });
    }
    c.get_property_rooted(target, key)
}

/// `has(target, key)`.
pub(crate) fn scope_has(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Scope { sandbox, .. } = scope(c)?;
    let target = arg(c, args, 0);
    let key = arg(c, args, 1);
    let found = c.has_property_rooted(sandbox, key)? || c.has_property_rooted(target, key)?;
    Ok(c.boolean(found))
}

fn defined_descriptor(
    c: &mut Context<'_>,
    object: RootId,
    key: RootId,
) -> Result<bool, RootedError> {
    Ok(c.own_property_fields_rooted(object, key)?.is_some())
}

fn forget(c: &mut Context<'_>, record: RootId, key: RootId) -> Result<(), RootedError> {
    let forwarded = get(c, record, record::FORWARDED)?;
    c.delete_property_rooted(forwarded, key)?;
    Ok(())
}

fn remembered(
    c: &mut Context<'_>,
    record: RootId,
    key: RootId,
) -> Result<Option<RootId>, RootedError> {
    let forwarded = get(c, record, record::FORWARDED)?;
    Ok(c.own_property_fields_rooted(forwarded, key)?
        .and_then(|fields| fields.value))
}

/// The fields of a descriptor object as `FromPropertyDescriptor` made it.
fn stored_fields(c: &mut Context<'_>, descriptor: RootId) -> Result<DescriptorFields, RootedError> {
    let mut fields = DescriptorFields::default();
    let flag = |c: &mut Context<'_>, name: &str| -> Result<Option<bool>, RootedError> {
        let value = get(c, descriptor, name)?;
        Ok(defined(c, value).then(|| {
            c.rooted_value(value)
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
        }))
    };
    if c.has_own_property_rooted(descriptor, "value")? {
        fields.value = Some(get(c, descriptor, "value")?);
        fields.writable = flag(c, "writable")?;
    } else {
        fields.get = Some(get(c, descriptor, "get")?);
        fields.set = Some(get(c, descriptor, "set")?);
    }
    fields.enumerable = flag(c, "enumerable")?;
    fields.configurable = flag(c, "configurable")?;
    Ok(fields)
}

/// Whether two descriptor objects describe the same property state.
fn same_descriptor(c: &mut Context<'_>, left: RootId, right: RootId) -> Result<bool, RootedError> {
    let (left, right) = (stored_fields(c, left)?, stored_fields(c, right)?);
    let same_root =
        |c: &mut Context<'_>, left: Option<RootId>, right: Option<RootId>| match (left, right) {
            (Some(left), Some(right)) => c.same_value_rooted(left, right),
            (None, None) => Ok(true),
            _ => Ok(false),
        };
    Ok(left.writable == right.writable
        && left.enumerable == right.enumerable
        && left.configurable == right.configurable
        && same_root(c, left.value, right.value)?
        && same_root(c, left.get, right.get)?
        && same_root(c, left.set, right.set)?)
}

/// A copy of the data descriptor `descriptor` whose value is `replacement` when it holds
/// `original`: a context's self-reference is the global inside and the sandbox outside.
fn swap_self_reference(
    c: &mut Context<'_>,
    descriptor: RootId,
    original: RootId,
    replacement: RootId,
) -> Result<RootId, RootedError> {
    if !c.has_own_property_rooted(descriptor, "value")? {
        return Ok(descriptor);
    }
    let value = get(c, descriptor, "value")?;
    if !c.strict_equal_rooted(value, original)? {
        return Ok(descriptor);
    }
    let copy = c.object_rooted()?;
    for name in ["value", "writable", "enumerable", "configurable"] {
        let field = if name == "value" {
            replacement
        } else {
            get(c, descriptor, name)?
        };
        c.assign_named_property_rooted(copy, name, field)?;
    }
    Ok(copy)
}

fn intrinsic(c: &mut Context<'_>, record: RootId, key: RootId) -> Result<bool, RootedError> {
    let intrinsic = get(c, record, record::INTRINSIC)?;
    defined_descriptor(c, intrinsic, key)
}

/// After an evaluation: global properties the script created or changed become the
/// sandbox's; shared names the script deleted leave the sandbox.
fn reflect_globals(
    c: &mut Context<'_>,
    record: RootId,
    sandbox: RootId,
    global: RootId,
) -> Result<(), RootedError> {
    for key in c.own_keys_rooted(global)? {
        reflect_global(c, record, sandbox, global, key)?;
    }
    drop_deleted_shared(c, record, sandbox, global)
}

/// Reflect one global property the evaluation may have created or changed onto the sandbox.
fn reflect_global(
    c: &mut Context<'_>,
    record: RootId,
    sandbox: RootId,
    global: RootId,
    key: RootId,
) -> Result<(), RootedError> {
    let shared = remembered(c, record, key)?;
    if shared.is_none() && intrinsic(c, record, key)? {
        return Ok(());
    }
    let descriptor = c.own_property_descriptor_rooted(global, key)?;
    if let Some(shared) = shared {
        if same_descriptor(c, descriptor, shared)? {
            return Ok(());
        }
    }
    let outside = swap_self_reference(c, descriptor, global, sandbox)?;
    let current = c.own_property_descriptor_rooted(sandbox, key)?;
    let assignable = defined(c, current) && assigns_value_in_place(c, outside, current)?;
    if assignable {
        let value = get(c, outside, "value")?;
        c.set_property_rooted(sandbox, key, value, sandbox)?;
    } else {
        c.define_property_descriptor_rooted(sandbox, key, outside)?;
    }
    remember(c, record, key, descriptor)
}

/// Whether the sandbox's `current` property can take `outside`'s value by assignment: both
/// are data properties with the same attributes.
fn assigns_value_in_place(
    c: &mut Context<'_>,
    outside: RootId,
    current: RootId,
) -> Result<bool, RootedError> {
    let (outside_fields, current_fields) = (stored_fields(c, outside)?, stored_fields(c, current)?);
    Ok(outside_fields.value.is_some()
        && current_fields.value.is_some()
        && outside_fields.writable == current_fields.writable
        && outside_fields.enumerable == current_fields.enumerable
        && outside_fields.configurable == current_fields.configurable)
}

/// Shared names the evaluation deleted from the global leave the sandbox and the record.
fn drop_deleted_shared(
    c: &mut Context<'_>,
    record: RootId,
    sandbox: RootId,
    global: RootId,
) -> Result<(), RootedError> {
    let forwarded = get(c, record, record::FORWARDED)?;
    for key in c.own_keys_rooted(forwarded)? {
        if defined_descriptor(c, global, key)? {
            continue;
        }
        if let Some(shared) = remembered(c, record, key)? {
            let current = c.own_property_descriptor_rooted(sandbox, key)?;
            if defined(c, current) && same_descriptor(c, current, shared)? {
                c.delete_property_rooted(sandbox, key)?;
            }
        }
        forget(c, record, key)?;
    }
    Ok(())
}

/// Before an evaluation: the sandbox's own properties become the global's, with the same
/// descriptors; shared names the sandbox lost leave the global.
fn forward_sandbox(
    c: &mut Context<'_>,
    record: RootId,
    sandbox: RootId,
    global: RootId,
) -> Result<(), RootedError> {
    let forwarded = get(c, record, record::FORWARDED)?;
    for key in c.own_keys_rooted(forwarded)? {
        drop_lost_shared(c, record, sandbox, global, key)?;
    }
    for key in c.own_keys_rooted(sandbox)? {
        forward_key(c, record, sandbox, global, key)?;
    }
    Ok(())
}

/// A shared name the sandbox no longer has leaves the global, if the global still holds it
/// as the last sharing left it.
fn drop_lost_shared(
    c: &mut Context<'_>,
    record: RootId,
    sandbox: RootId,
    global: RootId,
    key: RootId,
) -> Result<(), RootedError> {
    let Some(shared) = remembered(c, record, key)? else {
        return Ok(());
    };
    if defined_descriptor(c, sandbox, key)? {
        return Ok(());
    }
    let own = c.own_property_descriptor_rooted(global, key)?;
    if defined(c, own) && same_descriptor(c, own, shared)? {
        c.delete_property_rooted(global, key)?;
        forget(c, record, key)?;
    }
    Ok(())
}

/// Shares one of the sandbox's own properties with the global, unless the global holds a
/// non-configurable property or a name the realm did not start with that it did not share.
fn forward_key(
    c: &mut Context<'_>,
    record: RootId,
    sandbox: RootId,
    global: RootId,
    key: RootId,
) -> Result<(), RootedError> {
    let descriptor = c.own_property_descriptor_rooted(sandbox, key)?;
    let descriptor = swap_self_reference(c, descriptor, sandbox, global)?;
    if let Some(own) = c.own_property_fields_rooted(global, key)? {
        if own.configurable == Some(false) {
            return Ok(());
        }
        if !intrinsic(c, record, key)? && remembered(c, record, key)?.is_none() {
            return Ok(());
        }
    }
    let defined_on_global = c.define_property_descriptor_rooted(global, key, descriptor);
    if defined_on_global.is_ok() {
        remember(c, record, key, descriptor)?;
    }
    Ok(())
}
