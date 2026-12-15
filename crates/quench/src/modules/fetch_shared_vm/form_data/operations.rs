//! The `FormData` methods and the forEach and inspect and iterator steps over its entries.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::*;

pub(super) fn construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "FormData", None)?;
    let form = arg(c, args, 0);
    if !is_undefined(c, form) {
        return Err(type_error(
            c,
            "FormData constructor: Argument 1 could not be converted to: undefined.",
        ));
    }
    initialize(c, this)?;
    Ok(c.undefined())
}

/// `append(name, value)` or `set(name, value)`, by `member`.
pub(super) fn append_or_set(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let state = slots(c, this)?;
    let operation = if member == Member::Append {
        "append"
    } else {
        "set"
    };
    required(c, args, NAME_VALUE_ARGS, &format!("FormData.{operation}"))?;
    let (name, value) = entry(c, operation, args)?;
    if member == Member::Append {
        append_entry(c, state, name, value)?;
    } else {
        set_entry(c, state, name, value)?;
    }
    Ok(c.undefined())
}

/// `set(name, value)`: the first entry named `name` becomes the new entry, and the others of
/// that name are dropped.
fn set_entry(
    c: &mut Context<'_>,
    state: RootId,
    name: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let wanted = c.to_string(name)?;
    let mut list = Vec::new();
    let mut replaced = false;
    for (existing, existing_value) in entries(c, state)? {
        if same_name(c, existing, &wanted)? {
            if !replaced {
                list.push((name, value));
                replaced = true;
            }
        } else {
            list.push((existing, existing_value));
        }
    }
    if !replaced {
        list.push((name, value));
    }
    set_entries(c, state, &list)
}

pub(super) fn delete(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    required(c, args, 1, "FormData.delete")?;
    let wanted = usv_string(c, args[0])?;
    let mut list = Vec::new();
    for (name, value) in entries(c, state)? {
        if !same_name(c, name, &wanted)? {
            list.push((name, value));
        }
    }
    set_entries(c, state, &list)?;
    Ok(c.undefined())
}

/// `get(name)`, `getAll(name)` or `has(name)`, by `member`.
pub(super) fn get_family(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let state = slots(c, this)?;
    let operation = match member {
        Member::Get => "FormData.get",
        Member::GetAll => "FormData.getAll",
        Member::Construct
        | Member::Append
        | Member::Delete
        | Member::Has
        | Member::Set
        | Member::Keys
        | Member::Values
        | Member::Entries
        | Member::ForEach
        | Member::Inspect
        | Member::IteratorNext => "FormData.has",
    };
    required(c, args, 1, operation)?;
    let wanted = usv_string(c, args[0])?;
    let mut found = Vec::new();
    for (name, value) in entries(c, state)? {
        if same_name(c, name, &wanted)? {
            found.push(value);
        }
    }
    Ok(match member {
        Member::Get => found.first().copied().unwrap_or_else(|| c.null()),
        Member::GetAll => c.array_rooted(&found)?,
        Member::Construct
        | Member::Append
        | Member::Delete
        | Member::Has
        | Member::Set
        | Member::Keys
        | Member::Values
        | Member::Entries
        | Member::ForEach
        | Member::Inspect
        | Member::IteratorNext => c.boolean(!found.is_empty()),
    })
}

pub(super) fn for_each(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    let callback = arg(c, args, 0);
    if !c.is_callable_rooted(callback)? {
        return Err(type_error(
            c,
            "Failed to execute 'forEach' on 'FormData': parameter 1 is not of type 'Function'.",
        ));
    }
    let receiver = arg(c, args, 1);
    let mut index = 0;
    loop {
        let list = entries(c, state)?;
        let Some(&(name, value)) = list.get(index) else {
            break;
        };
        c.call_rooted(callback, receiver, &[value, name, this])?;
        index += 1;
    }
    Ok(c.undefined())
}

pub(super) fn inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    let data = c.object_rooted()?;
    let mut grouped: Vec<(String, Vec<RootId>)> = Vec::new();
    for (name, value) in entries(c, state)? {
        let name = c.to_string(name)?;
        match grouped.iter_mut().find(|(existing, _)| *existing == name) {
            Some((_, values)) => values.push(value),
            None => grouped.push((name, vec![value])),
        }
    }
    for (name, values) in grouped {
        let value = if values.len() == 1 {
            values[0]
        } else {
            c.array_rooted(&values)?
        };
        let key = c.string_rooted(&name);
        define_data(c, data, &[(Key::Rooted(key), value)], Attrs::ENUMERABLE)?;
    }
    custom_inspect(c, this, "FormData", data, args)
}

pub(super) fn iterator_next(c: &mut Context<'_>, this: RootId) -> Outcome {
    let Some(state) = private_slot::read(c, this, Slot::FormDataIterator)? else {
        return Err(type_error(
            c,
            "'next' called on an object that does not implement interface FormData Iterator.",
        ));
    };
    let target = get(c, state, TARGET)?;
    let target = slots(c, target)?;
    let list = entries(c, target)?;
    let index = num(c, state, INDEX)? as usize;
    let Some(&(name, value)) = list.get(index) else {
        let undefined = c.undefined();
        return crate::modules::webstreams_shared_vm::read_result(c, undefined, true);
    };
    put_num(c, state, INDEX, (index + 1) as f64)?;
    let kind = num(c, state, KIND)?;
    let result = if kind == KEYS {
        name
    } else if kind == VALUES {
        value
    } else {
        c.array_rooted(&[name, value])?
    };
    crate::modules::webstreams_shared_vm::read_result(c, result, false)
}
