//! What a value is as a stream: the node, web, iterable and transform shapes it can take.

use super::*;

pub(crate) fn is_readable_node_stream(
    c: &mut Context<'_>,
    object: RootId,
    strict: bool,
) -> Result<bool, RootedError> {
    if !c.truthy_rooted(object)?
        || !has_function(c, object, "pipe")?
        || !has_function(c, object, "on")?
    {
        return Ok(false);
    }
    if strict && (!has_function(c, object, "pause")? || !has_function(c, object, "resume")?) {
        return Ok(false);
    }
    if truthy_member(c, object, "_writableState")? {
        let readable_state = get(c, object, "_readableState")?;
        let readable = optional(c, readable_state, "readable")?;
        if is_false(c, readable) || !c.truthy_rooted(readable_state)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn is_writable_node_stream(
    c: &mut Context<'_>,
    object: RootId,
) -> Result<bool, RootedError> {
    if !c.truthy_rooted(object)?
        || !has_function(c, object, "write")?
        || !has_function(c, object, "on")?
    {
        return Ok(false);
    }
    if truthy_member(c, object, "_readableState")? {
        let writable_state = get(c, object, "_writableState")?;
        let writable = optional(c, writable_state, "writable")?;
        return Ok(!is_false(c, writable));
    }
    Ok(true)
}

pub(crate) fn is_duplex_node_stream(
    c: &mut Context<'_>,
    object: RootId,
) -> Result<bool, RootedError> {
    Ok(c.truthy_rooted(object)?
        && has_function(c, object, "pipe")?
        && truthy_member(c, object, "_readableState")?
        && has_function(c, object, "on")?
        && has_function(c, object, "write")?)
}

pub(crate) fn is_node_stream(c: &mut Context<'_>, object: RootId) -> Result<bool, RootedError> {
    if !c.truthy_rooted(object)? {
        return Ok(false);
    }
    Ok(truthy_member(c, object, "_readableState")?
        || truthy_member(c, object, "_writableState")?
        || (has_function(c, object, "write")? && has_function(c, object, "on")?)
        || (has_function(c, object, "pipe")? && has_function(c, object, "on")?))
}

pub(crate) fn is_readable_stream(c: &mut Context<'_>, object: RootId) -> Result<bool, RootedError> {
    Ok(c.truthy_rooted(object)?
        && !is_node_stream(c, object)?
        && has_function(c, object, "pipeThrough")?
        && has_function(c, object, "getReader")?
        && has_function(c, object, "cancel")?)
}

pub(crate) fn is_writable_stream(c: &mut Context<'_>, object: RootId) -> Result<bool, RootedError> {
    Ok(c.truthy_rooted(object)?
        && !is_node_stream(c, object)?
        && has_function(c, object, "getWriter")?
        && has_function(c, object, "abort")?)
}

fn is_object_typed(c: &mut Context<'_>, value: RootId) -> bool {
    matches!(
        c.value_type_rooted(value),
        Some(quench_runtime::ValueType::Object | quench_runtime::ValueType::Null)
    )
}

pub(crate) fn is_transform_stream(
    c: &mut Context<'_>,
    object: RootId,
) -> Result<bool, RootedError> {
    if !c.truthy_rooted(object)? || is_node_stream(c, object)? {
        return Ok(false);
    }
    let readable = get(c, object, "readable")?;
    let writable = get(c, object, "writable")?;
    Ok(is_object_typed(c, readable) && is_object_typed(c, writable))
}

pub(crate) fn is_web_stream(c: &mut Context<'_>, object: RootId) -> Result<bool, RootedError> {
    Ok(is_readable_stream(c, object)?
        || is_writable_stream(c, object)?
        || is_transform_stream(c, object)?)
}

/// `isIterable(obj, isAsync)`: `None` accepts either protocol.
pub(crate) fn is_iterable(
    c: &mut Context<'_>,
    object: RootId,
    asynchronous: Option<bool>,
) -> Result<bool, RootedError> {
    if is_nullish(c, object) {
        return Ok(false);
    }
    let intrinsics = intrinsic(c, |i| *i)?;
    let protocol = |c: &mut Context<'_>, slot: Slot| -> Result<bool, RootedError> {
        let value = c.get_property_rooted(object, intrinsics.slot(slot))?;
        c.is_callable_rooted(value)
    };
    match asynchronous {
        Some(true) => protocol(c, Slot::AsyncIterator),
        Some(false) => protocol(c, Slot::Iterator),
        None => Ok(protocol(c, Slot::AsyncIterator)? || protocol(c, Slot::Iterator)?),
    }
}
