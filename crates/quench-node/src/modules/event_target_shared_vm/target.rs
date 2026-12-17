//! An EventTarget object: its constructor, the brand `isEventTarget` reads, access to its
//! listener table, and its inspection.
use super::class::{custom_inspect, Shallow};
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::node_errors_shared_vm::ensure;

/// Gives `target` an EventTarget's state: an empty listener table and the default listener
/// limit (`initEventTarget`).
pub(in crate::modules) fn initialize_target(
    c: &mut Context<'_>,
    target: RootId,
    maximum: RootId,
) -> Result<(), RootedError> {
    let table = c.null_object_rooted()?;
    attach_slot(c, target, TARGET_SLOT, table)?;
    let data = api(c)?;
    let max_key = get(c, data, "maxKey")?;
    define_data(
        c,
        target,
        &[(Key::Rooted(max_key), maximum)],
        Attrs::ENUMERABLE,
    )?;
    let warned_key = get(c, data, "warnedKey")?;
    let no = c.boolean(false);
    define_data(
        c,
        target,
        &[(Key::Rooted(warned_key), no)],
        Attrs::ENUMERABLE,
    )?;
    Ok(())
}

/// `new EventTarget()`.
pub(crate) fn event_target_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "EventTarget", None)?;
    let data = api(c)?;
    let maximum = get(c, data, "defaultMaxListeners")?;
    initialize_target(c, receiver, maximum)?;
    Ok(c.undefined())
}

/// The receiver's listener table, when it is an EventTarget (`isEventTarget`: its
/// constructor carries the brand).
pub(super) fn target_table(c: &mut Context<'_>, receiver: RootId) -> Result<RootId, RootedError> {
    ensure(is_event_target(c, receiver)?, || {
        invalid_this_of(c, "EventTarget")
    })?;
    receiver_slot(c, receiver, TARGET_SLOT, "EventTarget")
}

/// Node's `isEventTarget`: `obj?.constructor?.[kIsEventTarget]`.
pub(in crate::modules) fn is_event_target(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<bool, RootedError> {
    if !is_object_like(c, value)? {
        return Ok(false);
    }
    let constructor = get(c, value, "constructor")?;
    if is_nullish(c, constructor) {
        return Ok(false);
    }
    let data = api(c)?;
    let brand = get(c, data, "brandKey")?;
    let branded = c.get_property_rooted(constructor, brand)?;
    c.truthy_rooted(branded)
}

/// `[util.inspect.custom]`: `EventTarget {}`.
pub(crate) fn event_target_inspect(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    target_table(c, receiver)?;
    let body = c.object_rooted()?;
    custom_inspect(c, receiver, body, args, Shallow::Name)
}
