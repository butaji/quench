//! Internal slots of host classes (Node's `#private` fields): own properties keyed by
//! host-private symbols, which script can neither see nor reach. Each slot's symbol is
//! made once per realm and cached under its name.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{Context, node_state};
use quench_runtime::{RootId, RootedError};

fn symbol(c: &mut Context<'_>, name: &str) -> Result<RootId, RootedError> {
    if let Some(symbol) = node_state(c).borrow().apis.builtin_cache.get(name).copied() {
        return Ok(symbol);
    }
    let symbol = c.private_symbol_rooted(Some(name.trim_start_matches('\0')));
    let symbol = c.retain(symbol)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(name.to_owned(), symbol);
    Ok(symbol)
}

/// The slot's value, or `None` when `object` has no such slot (the receiver check).
pub(crate) fn read(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(object)? {
        return Ok(None);
    }
    let symbol = symbol(c, name)?;
    if c.own_property_fields_rooted(object, symbol)?.is_none() {
        return Ok(None);
    }
    c.get_property_rooted(object, symbol).map(Some)
}

pub(crate) fn write(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let symbol = symbol(c, name)?;
    install_members(
        c,
        object,
        &[Member::Data(Key::Rooted(symbol), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[value],
    )?;
    Ok(())
}
