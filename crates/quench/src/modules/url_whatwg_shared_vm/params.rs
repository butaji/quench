//! `URLSearchParams` state and methods: the name/value list, its parsing and serialization,
//! and the list-editing methods (`append`, `set`, `sort`, ...).
use super::*;
use quench_runtime::RootedIterator;

/// `application/x-www-form-urlencoded` parsing.
pub(super) fn parse_pairs(query: &str) -> Pairs {
    url::form_urlencoded::parse(query.as_bytes())
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect()
}

fn serialize_pairs(pairs: &Pairs) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter())
        .finish()
}

pub(super) fn store_pairs(
    c: &mut Context<'_>,
    params: RootId,
    pairs: &Pairs,
) -> Result<(), RootedError> {
    let mut values = Vec::with_capacity(pairs.len() * NAME_VALUE);
    for (name, value) in pairs {
        values.push(c.string_rooted(name));
        values.push(c.string_rooted(value));
    }
    let list = c.array_rooted(&values)?;
    slots::write(c, params, LIST_SLOT, list)
}

fn load_pairs(c: &mut Context<'_>, list: RootId) -> Result<Pairs, RootedError> {
    let values = c.array_like_values_rooted(list)?;
    let mut pairs = Vec::with_capacity(values.len() / NAME_VALUE);
    for [name, value] in values.as_chunks::<NAME_VALUE>().0 {
        pairs.push((c.to_string(*name)?, c.to_string(*value)?));
    }
    Ok(pairs)
}

/// The receiver's pairs; the receiver check of Node's private fields.
pub(super) fn this_pairs(c: &mut Context<'_>, this: RootId) -> Result<Pairs, RootedError> {
    match slots::read(c, this, LIST_SLOT)? {
        Some(list) => load_pairs(c, list),
        None => Err(coded_type_error(
            c,
            "Value of \"this\" must be of type URLSearchParams",
            crate::modules::codes::INVALID_THIS,
        )?),
    }
}

/// Stores the pairs and, for a URL's params, its query (`#updateURL`).
fn commit(c: &mut Context<'_>, this: RootId, pairs: &Pairs) -> Result<(), RootedError> {
    store_pairs(c, this, pairs)?;
    if let Some(owner) = slots::read(c, this, OWNER_SLOT)? {
        let mut url = this_url(c, owner)?;
        let query = serialize_pairs(pairs);
        url.set_query((!query.is_empty()).then_some(query.as_str()));
        let href = c.string_rooted(url.as_str());
        slots::write(c, owner, HREF_SLOT, href)?;
    }
    Ok(())
}

fn invalid_tuple(c: &mut Context<'_>) -> Result<RootedError, RootedError> {
    coded_type_error(
        c,
        "Each query pair must be an iterable [name, value] tuple",
        crate::modules::codes::INVALID_TUPLE,
    )
}

/// Whether `value` is a URLSearchParams.
pub(crate) fn is_search_params(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    Ok(slots::read(c, value, LIST_SLOT)?.is_some())
}

/// `new URLSearchParams(init)`.
pub(crate) fn construct_params(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if c.new_target_rooted().is_none() {
        let error = c.type_error_rooted(
            "Class constructor URLSearchParams cannot be invoked without 'new'",
        )?;
        return Err(c.throw(error));
    }
    let init = arg(c, args, 0);
    let pairs = match type_of(c, init) {
        ValueType::Undefined | ValueType::Null => Pairs::new(),
        ValueType::Object | ValueType::Function => pairs_from_object(c, init)?,
        _ => {
            let text = usv_string(c, init)?;
            parse_pairs(text.strip_prefix('?').unwrap_or(&text))
        }
    };
    store_pairs(c, this, &pairs)?;
    Ok(this)
}

/// The pairs `init` gives: an existing params' list, an iterable of tuples, or a record.
fn pairs_from_object(c: &mut Context<'_>, init: RootId) -> Result<Pairs, RootedError> {
    if let Some(list) = slots::read(c, init, LIST_SLOT)? {
        return load_pairs(c, list);
    }
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let iterator_key = get(c, symbol, "iterator")?;
    let method = c.get_property_rooted(init, iterator_key)?;
    if type_of(c, method).is_nullish() {
        return record_pairs(c, init);
    }
    iterable_pairs(c, init, method, iterator_key)
}

/// The pairs of an iterable of `[name, value]` tuples.
fn iterable_pairs(
    c: &mut Context<'_>,
    init: RootId,
    method: RootId,
    iterator_key: RootId,
) -> Result<Pairs, RootedError> {
    if !c.is_callable_rooted(method)? {
        return Err(coded_type_error(
            c,
            "Query pairs must be iterable",
            crate::modules::codes::ARG_NOT_ITERABLE,
        )?);
    }
    let iterator = c.iterator_rooted(init)?;
    let mut pairs = Pairs::new();
    while let Some(pair) = c.iterator_step_rooted(&iterator)? {
        pairs.push(pair_step(c, &iterator, pair, iterator_key)?);
    }
    Ok(pairs)
}

/// One tuple of an iterable; the iterator is closed when the tuple is unusable.
fn pair_step(
    c: &mut Context<'_>,
    iterator: &RootedIterator,
    pair: RootId,
    iterator_key: RootId,
) -> Result<(String, String), RootedError> {
    let elements = match pair_elements(c, pair, iterator_key) {
        Ok(elements) => elements,
        Err(error) => {
            let _ = c.iterator_close_rooted(iterator);
            return Err(error);
        }
    };
    let [name, value] = elements.as_slice() else {
        let _ = c.iterator_close_rooted(iterator);
        return Err(invalid_tuple(c)?);
    };
    Ok((name.clone(), value.clone()))
}

/// The pairs of a record's own enumerable string keys; a repeated key keeps its first place.
fn record_pairs(c: &mut Context<'_>, init: RootId) -> Result<Pairs, RootedError> {
    let mut pairs = Pairs::new();
    let mut positions: Vec<(String, usize)> = Vec::new();
    for key in c.own_keys_rooted(init)? {
        let Some(fields) = c.own_property_fields_rooted(init, key)? else {
            continue;
        };
        if fields.enumerable != Some(true) {
            continue;
        }
        let name = usv_string(c, key)?;
        let value = c.get_property_rooted(init, key)?;
        let value = usv_string(c, value)?;
        match positions.iter().find(|(existing, _)| *existing == name) {
            Some(&(_, position)) => pairs[position].1 = value,
            None => {
                positions.push((name.clone(), pairs.len()));
                pairs.push((name, value));
            }
        }
    }
    Ok(pairs)
}

/// One query pair's strings: an array's elements or an iterable's values.
fn pair_elements(
    c: &mut Context<'_>,
    pair: RootId,
    iterator_key: RootId,
) -> Result<Vec<String>, RootedError> {
    if type_of(c, pair).is_nullish() {
        return Err(invalid_tuple(c)?);
    }
    if c.is_array_rooted(pair)? {
        let length = get(c, pair, "length")?;
        if c.to_number(length)? != NAME_VALUE as f64 {
            return Err(invalid_tuple(c)?);
        }
        let name = get(c, pair, "0")?;
        let value = get(c, pair, "1")?;
        return Ok(vec![usv_string(c, name)?, usv_string(c, value)?]);
    }
    let iterable = c.is_object_rooted(pair)? && {
        let method = c.get_property_rooted(pair, iterator_key)?;
        c.is_callable_rooted(method)?
    };
    if !iterable {
        return Err(invalid_tuple(c)?);
    }
    let iterator = c.iterator_rooted(pair)?;
    let mut elements = Vec::new();
    while let Some(element) = c.iterator_step_rooted(&iterator)? {
        elements.push(usv_string(c, element)?);
    }
    Ok(elements)
}

/// The arguments a params method requires, as strings; `ERR_MISSING_ARGS` when absent.
fn required(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    count: usize,
) -> Result<(Pairs, Vec<String>), RootedError> {
    let pairs = this_pairs(c, this)?;
    if args.len() < count {
        let names = ["name", "value"];
        return Err(missing_args(c, &names[..count])?);
    }
    let mut strings = Vec::with_capacity(count);
    for &value in &args[..count] {
        strings.push(usv_string(c, value)?);
    }
    Ok((pairs, strings))
}

/// The optional `value` of `delete` and `has`.
fn optional_value(c: &mut Context<'_>, args: &[RootId]) -> Result<Option<String>, RootedError> {
    match args
        .get(1)
        .copied()
        .filter(|value| type_of(c, *value) != ValueType::Undefined)
    {
        Some(value) => Ok(Some(usv_string(c, value)?)),
        None => Ok(None),
    }
}

pub(crate) fn append(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (mut pairs, strings) = required(c, this, args, NAME_VALUE)?;
    pairs.push((strings[0].clone(), strings[1].clone()));
    commit(c, this, &pairs)?;
    Ok(c.undefined())
}

pub(crate) fn delete(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (mut pairs, strings) = required(c, this, args, 1)?;
    let value = optional_value(c, args)?;
    pairs.retain(|(name, current)| {
        !(*name == strings[0] && value.as_ref().is_none_or(|value| value == current))
    });
    commit(c, this, &pairs)?;
    Ok(c.undefined())
}

pub(crate) fn get_value(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (pairs, strings) = required(c, this, args, 1)?;
    match pairs.iter().find(|(name, _)| *name == strings[0]) {
        Some((_, value)) => Ok(c.string_rooted(value)),
        None => Ok(c.null()),
    }
}

pub(crate) fn get_all(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (pairs, strings) = required(c, this, args, 1)?;
    let values = pairs
        .iter()
        .filter(|(name, _)| *name == strings[0])
        .map(|(_, value)| c.string_rooted(value))
        .collect::<Vec<_>>();
    c.array_rooted(&values)
}

pub(crate) fn has(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (pairs, strings) = required(c, this, args, 1)?;
    let value = optional_value(c, args)?;
    let found = pairs.iter().any(|(name, current)| {
        *name == strings[0] && value.as_ref().is_none_or(|value| value == current)
    });
    Ok(c.boolean(found))
}

pub(crate) fn set(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (mut pairs, strings) = required(c, this, args, NAME_VALUE)?;
    let (name, value) = (&strings[0], &strings[1]);
    match pairs.iter().position(|(current, _)| current == name) {
        Some(first) => {
            pairs[first].1.clone_from(value);
            let mut index = 0;
            pairs.retain(|(current, _)| {
                index += 1;
                index - 1 == first || current != name
            });
        }
        None => pairs.push((name.clone(), value.clone())),
    }
    commit(c, this, &pairs)?;
    Ok(c.undefined())
}

/// `params.sort()`: a stable sort by name in UTF-16 code unit order.
pub(crate) fn sort(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let mut pairs = this_pairs(c, this)?;
    pairs.sort_by(|left, right| left.0.encode_utf16().cmp(right.0.encode_utf16()));
    commit(c, this, &pairs)?;
    Ok(c.undefined())
}

pub(crate) fn params_to_string(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let pairs = this_pairs(c, this)?;
    Ok(c.string_rooted(&serialize_pairs(&pairs)))
}

pub(crate) fn size(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let pairs = this_pairs(c, this)?;
    Ok(c.number(pairs.len() as f64))
}

/// `params.forEach(callback, thisArg)`, reading the live list after each call.
pub(crate) fn for_each(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    this_pairs(c, this)?;
    let callback = arg(c, args, 0);
    if !c.is_callable_rooted(callback)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, callback, "callback", "function",
        )?);
    }
    let receiver = arg(c, args, 1);
    let mut index = 0;
    loop {
        let pairs = this_pairs(c, this)?;
        let Some((name, value)) = pairs.get(index) else {
            break;
        };
        let name = c.string_rooted(name);
        let value = c.string_rooted(value);
        c.call_rooted(callback, receiver, &[value, name, this])?;
        index += 1;
    }
    Ok(c.undefined())
}
