//! The `Headers` methods and their iterators: each member's operation over the header list.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::*;

pub(super) fn construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "Headers", None)?;
    let state = initialize(c, this, Guard::None)?;
    let init = arg(c, args, 0);
    if c.rooted_value(init).is_some_and(|value| value.is_null()) {
        return Err(type_error(c, NOT_CONVERTIBLE));
    }
    fill(c, state, init)?;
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
        "Headers.append"
    } else {
        "Headers.set"
    };
    required(c, args, NAME_VALUE_PAIR, operation)?;
    let (name, value) = checked(c, operation, args[0], Some(args[1]))?;
    require_mutable(c, state)?;
    let value = value.unwrap_or_default();
    if member == Member::Append {
        append_raw(c, state, &name, &value)?;
    } else {
        set_raw(c, state, &name, &value)?;
    }
    Ok(c.undefined())
}

pub(super) fn delete(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    required(c, args, 1, "Headers.delete")?;
    let (name, _) = checked(c, "Headers.delete", args[0], None)?;
    require_mutable(c, state)?;
    delete_raw(c, state, &name.to_ascii_lowercase())?;
    Ok(c.undefined())
}

/// `get(name)` or `has(name)`, by `member`.
pub(super) fn get_or_has(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let state = slots(c, this)?;
    let operation = if member == Member::Get {
        "Headers.get"
    } else {
        "Headers.has"
    };
    required(c, args, 1, operation)?;
    let (name, _) = checked(c, operation, args[0], None)?;
    let value = get_raw(c, state, &name)?;
    Ok(match (member, value) {
        (Member::Has, value) => c.boolean(value.is_some()),
        (_, Some(value)) => c.string_rooted(&value),
        (_, None) => c.null(),
    })
}

pub(super) fn get_set_cookie(c: &mut Context<'_>, this: RootId) -> Outcome {
    let state = slots(c, this)?;
    let cookies = get(c, state, COOKIES)?;
    let values = c.array_like_values_rooted(cookies)?;
    c.array_rooted(&values)
}

/// `keys()`, `values()` or `entries()`: an iterator of `kind` over the sorted list.
pub(super) fn iterator(c: &mut Context<'_>, this: RootId, kind: f64) -> Outcome {
    slots(c, this)?;
    let classes = super::super::classes(c)?;
    let prototype = get(c, classes, super::super::table::HEADERS_ITERATOR)?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let kind = c.number(kind);
    let index = c.number(0.0);
    let state = record(c, &[TARGET, KIND, INDEX], &[this, kind, index])?;
    private_slot::write(c, object, Slot::HeadersIterator, state)?;
    Ok(object)
}

pub(super) fn for_each(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    let callback = arg(c, args, 0);
    if !c.is_callable_rooted(callback)? {
        return Err(type_error(
            c,
            "Failed to execute 'forEach' on 'Headers': parameter 1 is not of type 'Function'.",
        ));
    }
    let receiver = arg(c, args, 1);
    let mut index = 0;
    loop {
        let pairs = sorted_pairs(c, state)?;
        let pairs = c.array_like_values_rooted(pairs)?;
        let Some(&pair) = pairs.get(index) else {
            break;
        };
        let name = get(c, pair, "0")?;
        let value = get(c, pair, "1")?;
        c.call_rooted(callback, receiver, &[value, name, this])?;
        index += 1;
    }
    Ok(c.undefined())
}

pub(super) fn inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    let data = c.object_rooted()?;
    for (name, value) in raw_entries(c, state)? {
        let value = c.string_rooted(&value);
        let key = c.string_rooted(&name);
        define_data(c, data, &[(Key::Rooted(key), value)], Attrs::ENUMERABLE)?;
    }
    custom_inspect(c, this, "Headers", data, args)
}

pub(super) fn iterator_next(c: &mut Context<'_>, this: RootId) -> Outcome {
    let Some(state) = private_slot::read(c, this, Slot::HeadersIterator)? else {
        return Err(type_error(
            c,
            "'next' called on an object that does not implement interface Headers Iterator.",
        ));
    };
    let target = get(c, state, TARGET)?;
    let target = slots(c, target)?;
    let pairs = sorted_pairs(c, target)?;
    let pairs = c.array_like_values_rooted(pairs)?;
    let index = num(c, state, INDEX)? as usize;
    let Some(&pair) = pairs.get(index) else {
        let undefined = c.undefined();
        return crate::modules::webstreams_shared_vm::read_result(c, undefined, true);
    };
    put_num(c, state, INDEX, (index + 1) as f64)?;
    let kind = num(c, state, KIND)?;
    let value = if kind == KEYS {
        get(c, pair, "0")?
    } else if kind == VALUES {
        get(c, pair, "1")?
    } else {
        let name = get(c, pair, "0")?;
        let value = get(c, pair, "1")?;
        c.array_rooted(&[name, value])?
    };
    crate::modules::webstreams_shared_vm::read_result(c, value, false)
}
