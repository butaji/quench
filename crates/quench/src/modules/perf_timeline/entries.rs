//! Entries: the constructor, the entry records the host makes, and the getters, `toJSON` and
//! inspection every entry class shares.
use super::*;

/// `new PerformanceEntry()` and the other classes only the host makes.
pub(crate) fn entry_constructor(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Err(illegal_constructor(c))
}

/// An entry of the class whose prototype `prototype` names, with `fields`.
pub(super) fn create_entry(
    c: &mut Context<'_>,
    prototype: &str,
    names: &'static [&'static str],
    fields: &[RootId],
) -> Outcome {
    let entry = c.object_rooted()?;
    let prototype = api_member(c, prototype)?;
    c.set_prototype_rooted(entry, prototype)?;
    let record = c.record_rooted(false, names, fields)?;
    attach_slot(c, entry, api::ENTRY_SLOT, record)?;
    Ok(entry)
}

/// `createPerformanceNodeEntry(name, type, start, duration, detail)`.
pub(crate) fn node_entry(
    c: &mut Context<'_>,
    name: RootId,
    entry_type: &str,
    start: f64,
    duration: f64,
    detail: RootId,
) -> Outcome {
    let entry_type = c.string_rooted(entry_type);
    let start = c.number(start);
    let duration = c.number(duration);
    create_entry(
        c,
        api::NODE_ENTRY_PROTOTYPE,
        &ENTRY_FIELDS,
        &[name, entry_type, start, duration, detail],
    )
}

pub(super) fn entry_record(c: &mut Context<'_>, receiver: RootId, class: &str) -> Outcome {
    receiver_slot(c, receiver, api::ENTRY_SLOT, class)
}

fn entry_field(c: &mut Context<'_>, receiver: RootId, field: &str) -> Outcome {
    let record = entry_record(c, receiver, "PerformanceEntry")?;
    get(c, record, field)
}

pub(crate) fn entry_name(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    entry_field(c, receiver, "name")
}

pub(crate) fn entry_type(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    entry_field(c, receiver, "entryType")
}

pub(crate) fn entry_start_time(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    entry_field(c, receiver, "startTime")
}

pub(crate) fn entry_duration(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    entry_field(c, receiver, "duration")
}

/// `get detail`, checked against the class the getter's data names.
pub(crate) fn entry_detail(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let class = c.host_function_data()?;
    let class = c.to_string(class)?;
    let record = entry_record(c, receiver, &class)?;
    get(c, record, "detail")
}

/// `toJSON()`: the record's fields the method's data names.
pub(crate) fn entry_to_json(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let names = c.host_function_data()?;
    let record = entry_record(c, receiver, "PerformanceEntry")?;
    let json = c.object_rooted()?;
    for name in c.array_like_values_rooted(names)? {
        let name = c.to_string(name)?;
        let value = get(c, record, &name)?;
        put(c, json, &name, value)?;
    }
    Ok(json)
}

pub(crate) fn entry_inspect(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let constructor = get(c, receiver, "constructor")?;
    let name = get(c, constructor, "name")?;
    let label = c.to_string(name)?;
    inspect_as(c, receiver, args, &label, |c| {
        call_method(c, receiver, "toJSON", &[])
    })
}
