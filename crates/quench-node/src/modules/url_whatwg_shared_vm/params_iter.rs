//! `URLSearchParams` iterators (`entries`, `keys`, `values`, `next`) and the
//! `util.inspect` renderings of a params object and of its iterators.
use super::params::this_pairs;
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// What an iterator over search params yields (`'key'`, `'value'`, `'key+value'`).
#[derive(Clone, Copy)]
enum Kind {
    Keys,
    Values,
    Entries,
}

fn iterator(c: &mut Context<'_>, this: RootId, kind: Kind) -> Result<RootId, RootedError> {
    this_pairs(c, this)?;
    classes(c)?;
    let prototype = cached(c, ITERATOR_PROTOTYPE)
        .ok_or_else(|| RootedError::host("URLSearchParams Iterator prototype missing"))?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let kind = c.number(kind as u8 as f64);
    let index = c.number(0.0);
    let state = c.array_rooted(&[this, kind, index])?;
    slots::write(c, object, ITERATOR_SLOT, state)?;
    Ok(object)
}

pub(crate) fn entries(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    iterator(c, this, Kind::Entries)
}

pub(crate) fn keys(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    iterator(c, this, Kind::Keys)
}

pub(crate) fn values(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    iterator(c, this, Kind::Values)
}

/// An iterator's (params, kind, position), the receiver check of its `next`.
fn iterator_state(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<(RootId, Kind, usize, RootId), RootedError> {
    let Some(state) = slots::read(c, this, ITERATOR_SLOT)? else {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_THIS,
            "Value of \"this\" must be of type URLSearchParamsIterator",
        ));
    };
    let params = get(c, state, "0")?;
    let kind = get(c, state, "1")?;
    let kind = match c.to_number(kind)? as u8 {
        0 => Kind::Keys,
        1 => Kind::Values,
        _ => Kind::Entries,
    };
    let index = get(c, state, "2")?;
    let index = c.to_number(index)? as usize;
    Ok((params, kind, index, state))
}

fn yielded(
    c: &mut Context<'_>,
    kind: Kind,
    name: &str,
    value: &str,
) -> Result<RootId, RootedError> {
    match kind {
        Kind::Keys => Ok(c.string_rooted(name)),
        Kind::Values => Ok(c.string_rooted(value)),
        Kind::Entries => {
            let name = c.string_rooted(name);
            let value = c.string_rooted(value);
            c.array_rooted(&[name, value])
        }
    }
}

pub(crate) fn iterator_next(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (params, kind, index, state) = iterator_state(c, this)?;
    let pairs = this_pairs(c, params)?;
    let result = c.object_rooted()?;
    match pairs.get(index) {
        Some((name, value)) => {
            let value = yielded(c, kind, name, value)?;
            c.assign_named_property_rooted(result, quench_runtime::static_name!("value"), value)?;
            let no = c.boolean(false);
            c.assign_named_property_rooted(result, quench_runtime::static_name!("done"), no)?;
            let next = c.number((index + 1) as f64);
            c.assign_named_property_rooted(state, "2", next)?;
        }
        None => {
            let undefined = c.undefined();
            c.assign_named_property_rooted(result, quench_runtime::static_name!("value"), undefined)?;
            let yes = c.boolean(true);
            c.assign_named_property_rooted(result, quench_runtime::static_name!("done"), yes)?;
        }
    }
    Ok(result)
}

/// The inner options a params inspector passes on: `{ ...ctx, depth: depth - 1 }`.
fn inner_options(
    c: &mut Context<'_>,
    depth: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let inner = c.object_rooted()?;
    if c.is_object_rooted(options)? {
        for key in c.enumerable_own_keys_rooted(options, true, true)? {
            let value = c.get_property_rooted(options, key)?;
            c.set_property_rooted(inner, key, value, inner)?;
        }
    }
    if type_of(c, depth) != ValueType::Null {
        let depth = c.to_number(depth)?;
        let depth = c.number(depth - 1.0);
        c.assign_named_property_rooted(inner, quench_runtime::static_name!("depth"), depth)?;
    }
    Ok(inner)
}

fn inspect_with(
    c: &mut Context<'_>,
    value: RootId,
    options: RootId,
) -> Result<String, RootedError> {
    let inspect = crate::modules::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let text = c.call_rooted(inspect, undefined, &[value, options])?;
    c.to_string(text)
}

/// One `name => value` entry of a params inspection.
fn inspect_entry(
    c: &mut Context<'_>,
    name: &str,
    value: &str,
    inner: RootId,
) -> Result<String, RootedError> {
    let name = c.string_rooted(name);
    let value = c.string_rooted(value);
    Ok(format!(
        "{} => {}",
        inspect_with(c, name, inner)?,
        inspect_with(c, value, inner)?
    ))
}

/// `[Object]`, stylized as a special value, for params nested past the depth limit.
fn exhausted_params(c: &mut Context<'_>, options: RootId) -> Result<RootId, RootedError> {
    let stylize = get(c, options, "stylize")?;
    let text = c.string_rooted("[Object]");
    let style = c.string_rooted("special");
    c.call_rooted(stylize, options, &[text, style])
}

/// The entries on one line when they fit `breakLength`, else one entry per line.
fn layout_entries(output: &[String], break_length: f64, name: &str) -> String {
    const SEPARATOR: &str = ", ";
    let length = output
        .iter()
        .map(|entry| {
            crate::modules::util_inspect_shared_vm::js_length(
                &crate::modules::util_strip::strip_vt_control_characters(entry),
            ) + SEPARATOR.len()
        })
        .sum::<usize>() as f64
        - SEPARATOR.len() as f64;
    if length > break_length {
        format!("{name} {{\n  {} }}", output.join(",\n  "))
    } else if !output.is_empty() {
        format!("{name} {{ {} }}", output.join(SEPARATOR))
    } else {
        format!("{name} {{}}")
    }
}

/// `params[util.inspect.custom](depth, ctx)`.
pub(crate) fn params_inspect(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let depth = arg(c, args, 0);
    let options = arg(c, args, 1);
    if depth_exhausted(c, depth) {
        return exhausted_params(c, options);
    }
    let pairs = this_pairs(c, this)?;
    let inner = inner_options(c, depth, options)?;
    let mut output = Vec::with_capacity(pairs.len());
    for (name, value) in &pairs {
        output.push(inspect_entry(c, name, value, inner)?);
    }
    let break_length = get(c, options, "breakLength")?;
    let break_length = c.to_number(break_length)?;
    let name = constructor_name(c, this, "URLSearchParams")?;
    let text = layout_entries(&output, break_length, &name);
    Ok(c.string_rooted(&text))
}

/// `iterator[util.inspect.custom](depth, ctx)`: the entries still ahead.
pub(crate) fn iterator_inspect(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let depth = arg(c, args, 0);
    let options = arg(c, args, 1);
    let (params, kind, index, _) = iterator_state(c, this)?;
    let pairs = this_pairs(c, params)?;
    let inner = inner_options(c, depth, options)?;
    let mut items = Vec::new();
    for (name, value) in pairs.iter().skip(index) {
        items.push(yielded(c, kind, name, value)?);
    }
    let all = c.array_rooted(&items)?;
    let multiline = inspect_with(c, all, inner)?.contains('\n');
    let mut parts = Vec::with_capacity(items.len());
    for item in items {
        parts.push(inspect_with(c, item, inner)?);
    }
    let body = if multiline {
        format!("\n  {}", parts.join(",\n  "))
    } else {
        format!(" {}", parts.join(", "))
    };
    Ok(c.string_rooted(&format!("URLSearchParams Iterator {{{body} }}")))
}
