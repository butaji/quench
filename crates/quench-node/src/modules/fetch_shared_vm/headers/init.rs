//! Filling a header list from a HeadersInit: another Headers, a sequence of name/value
//! pairs, or a record of names to values.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// The HeadersInit message for an argument that is neither a sequence nor a record.
pub(super) const NOT_CONVERTIBLE: &str = "Headers constructor: Argument 1 could not be converted to one of: sequence<sequence<ByteString>>, record<ByteString, ByteString>.";

/// Fills `state` from a HeadersInit (`fill(headers, object)`).
pub(crate) fn fill(c: &mut Context<'_>, state: RootId, init: RootId) -> Result<(), RootedError> {
    if is_undefined(c, init) {
        return Ok(());
    }
    if let Some(other) = private_slot::read(c, init, Slot::Headers)? {
        return fill_from_headers(c, state, other);
    }
    ensure(
        !(!c.is_object_rooted(init)? && !c.is_callable_rooted(init)?),
        || type_error(c, NOT_CONVERTIBLE),
    )?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let iterator_key = get(c, symbol, "iterator")?;
    let method = c.get_property_rooted(init, iterator_key)?;
    if is_nullish(c, method) {
        fill_from_record(c, state, init)
    } else {
        fill_from_sequence(c, state, init)
    }
}

/// Another Headers' sorted entries, appended in turn.
fn fill_from_headers(c: &mut Context<'_>, state: RootId, other: RootId) -> Result<(), RootedError> {
    for (name, value) in sorted(c, other)? {
        append_raw(c, state, &name, &value)?;
    }
    Ok(())
}

/// A sequence of pairs, each appended in turn.
fn fill_from_sequence(c: &mut Context<'_>, state: RootId, init: RootId) -> Result<(), RootedError> {
    let iterator = c.iterator_rooted(init)?;
    let mut index = 0;
    while let Some(pair) = c.iterator_step_rooted(&iterator)? {
        if !c.is_object_rooted(pair)? {
            let shown =
                crate::modules::console_format_shared_vm::inspect(c, pair, Default::default())?;
            return Err(type_error(
                c,
                &format!("Headers contructor: init[{index}] ({shown}) is not iterable."),
            ));
        }
        append_pair(c, state, pair)?;
        index += 1;
    }
    Ok(())
}

/// One `[name, value]` pair of a sequence, appended.
fn append_pair(c: &mut Context<'_>, state: RootId, pair: RootId) -> Result<(), RootedError> {
    let inner = c.iterator_rooted(pair)?;
    let mut values = Vec::new();
    while let Some(value) = c.iterator_step_rooted(&inner)? {
        values.push(value);
    }
    if values.len() != NAME_VALUE_PAIR {
        return Err(type_error(
            c,
            &format!(
                "Headers constructor: expected name/value pair to be length 2, found {}.",
                values.len()
            ),
        ));
    }
    let (name, value) = checked(c, "Headers.append", values[0], Some(values[1]))?;
    append_raw(c, state, &name, &value.unwrap_or_default())
}

/// A record's enumerable own string-keyed properties, appended in order.
fn fill_from_record(c: &mut Context<'_>, state: RootId, init: RootId) -> Result<(), RootedError> {
    for key in c.own_keys_rooted(init)? {
        if c.is_symbol_rooted(key)? {
            continue;
        }
        let enumerable = c.own_property_descriptor_rooted(init, key)?;
        if is_undefined(c, enumerable)
            || !crate::modules::webstreams_shared_vm::flag(c, enumerable, "enumerable")?
        {
            continue;
        }
        let value = c.get_property_rooted(init, key)?;
        let (name, value) = checked(c, "Headers.append", key, Some(value))?;
        append_raw(c, state, &name, &value.unwrap_or_default())?;
    }
    Ok(())
}
