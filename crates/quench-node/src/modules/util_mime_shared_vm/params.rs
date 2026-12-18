//! `MIMEParams`: the methods over the ordered name and value list, and its `toString`
//! encoding.
use super::*;

/// `encode`: a parameter value as `toString` writes it.
fn encode(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".to_owned();
    }
    if value.chars().all(token) {
        return value.to_owned();
    }
    let escaped: String = value
        .chars()
        .flat_map(|character| match character {
            '"' | '\\' => vec!['\\', character],
            _ => vec![character],
        })
        .collect();
    format!("\"{escaped}\"")
}

pub(super) fn serialize(pairs: &Pairs) -> String {
    pairs
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect::<Vec<_>>()
        .join(";")
}

pub(crate) fn construct_params(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    store(c, this, &Pairs::new())?;
    Ok(this)
}

fn name_argument(c: &mut Context<'_>, args: &[RootId]) -> Result<String, RootedError> {
    let undefined = c.undefined();
    let name = args.first().copied().unwrap_or(undefined);
    c.to_string(name)
}

pub(crate) fn params_delete(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let mut pairs = this_pairs(c, this)?;
    let name = name_argument(c, args)?;
    pairs.retain(|(existing, _)| *existing != name);
    store(c, this, &pairs)?;
    Ok(c.undefined())
}

pub(crate) fn params_get(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let pairs = this_pairs(c, this)?;
    let name = name_argument(c, args)?;
    match pairs.iter().find(|(existing, _)| *existing == name) {
        Some((_, value)) => Ok(c.string_rooted(value)),
        None => Ok(c.null()),
    }
}

pub(crate) fn params_has(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let pairs = this_pairs(c, this)?;
    let name = name_argument(c, args)?;
    let found = pairs.iter().any(|(existing, _)| *existing == name);
    Ok(c.boolean(found))
}

/// `params.set(name, value)`: validated, replacing in place or appending.
pub(crate) fn params_set(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let mut pairs = this_pairs(c, this)?;
    let name = name_argument(c, args)?;
    let undefined = c.undefined();
    let value = args.get(1).copied().unwrap_or(undefined);
    let value = c.to_string(value)?;
    let invalid = invalid_index(&name, token);
    if name.is_empty() || invalid.is_some() {
        return Err(syntax_error(c, "parameter name", &name, invalid)?);
    }
    if let Some(index) = invalid_index(&value, quoted_string) {
        return Err(syntax_error(c, "parameter value", &value, Some(index))?);
    }
    match pairs.iter_mut().find(|(existing, _)| *existing == name) {
        Some(pair) => pair.1 = value,
        None => pairs.push((name, value)),
    }
    store(c, this, &pairs)?;
    Ok(undefined)
}

pub(crate) fn params_to_string(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let pairs = this_pairs(c, this)?;
    Ok(c.string_rooted(&serialize(&pairs)))
}

/// The iterator over a snapshot of the parameters, by `PARAMS_METHODS` kind.
fn snapshot_iterator(
    c: &mut Context<'_>,
    this: RootId,
    select: fn(&mut Context<'_>, &(String, String)) -> Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    let pairs = this_pairs(c, this)?;
    let mut items = Vec::with_capacity(pairs.len());
    for pair in &pairs {
        items.push(select(c, pair)?);
    }
    let array = c.array_rooted(&items)?;
    let values = c.get_named_property_rooted(array, quench_runtime::static_name!("values"))?;
    c.call_rooted(values, array, &[])
}

pub(crate) fn params_entries(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    snapshot_iterator(c, this, |c, (name, value)| {
        let name = c.string_rooted(name);
        let value = c.string_rooted(value);
        c.array_rooted(&[name, value])
    })
}

pub(crate) fn params_keys(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    snapshot_iterator(c, this, |c, (name, _)| Ok(c.string_rooted(name)))
}

pub(crate) fn params_values(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    snapshot_iterator(c, this, |c, (_, value)| Ok(c.string_rooted(value)))
}
