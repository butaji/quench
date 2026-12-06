//! Validation of the arguments the stream constructors and methods receive.

use super::*;

/// A callback member of `source` as `createPromiseCallback(name, fn)` validates it:
/// `undefined` when absent, a function otherwise.
pub(crate) fn callback(c: &mut Context<'_>, source: RootId, member: &str, name: &str) -> Outcome {
    let value = get(c, source, member)?;
    if is_undefined(c, value) || c.is_callable_rooted(value)? {
        return Ok(value);
    }
    Err(crate::modules::util_shared_vm::argument_type_error(
        c, value, name, "function",
    )?)
}

/// The member of `object`, or `undefined` for a nullish object (`object?.member`).
pub(crate) fn optional(c: &mut Context<'_>, object: RootId, member: &str) -> Outcome {
    if is_nullish(c, object) {
        return Ok(c.undefined());
    }
    get(c, object, member)
}

// ---- Validation and errors

/// The objects Node's `validateObject` accepts for a dictionary argument.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dictionary {
    /// Objects, arrays and functions (`kValidateObjectAllowObjects`).
    Objects,
    /// Those, `null` too (`kValidateObjectAllowObjectsAndNull`).
    ObjectsAndNull,
    /// Plain objects only (`validateObject`'s default).
    Plain,
}

/// `validateObject(value, name, kind)`; `undefined` arguments are first given Node's
/// `kEmptyObject` default by the caller.
pub(crate) fn validate_dictionary(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    kind: Dictionary,
) -> Done {
    let is_null = c.rooted_value(value).is_some_and(|value| value.is_null());
    let callable = c.is_callable_rooted(value)?;
    let valid = match kind {
        Dictionary::Objects => !is_null && (c.is_object_rooted(value)? || callable),
        Dictionary::ObjectsAndNull => is_null || c.is_object_rooted(value)? || callable,
        Dictionary::Plain => !is_null && c.is_object_rooted(value)? && !c.is_array_rooted(value)?,
    };
    if valid {
        return Ok(());
    }
    Err(crate::modules::util_shared_vm::argument_type_error(
        c, value, name, "Object",
    )?)
}

/// An optional dictionary argument: Node's `kEmptyObject` default for `undefined`.
pub(crate) fn dictionary(
    c: &mut Context<'_>,
    args: &[RootId],
    index: usize,
    name: &str,
    kind: Dictionary,
) -> Outcome {
    let value = arg(c, args, index);
    if is_undefined(c, value) {
        return Ok(c.undefined());
    }
    validate_dictionary(c, value, name, kind)?;
    Ok(value)
}

/// `extractHighWaterMark(value, default)`.
pub(crate) fn high_water_mark(
    c: &mut Context<'_>,
    value: RootId,
    default: f64,
) -> Result<f64, RootedError> {
    if is_undefined(c, value) {
        return Ok(default);
    }
    let number = c.to_number(value)?;
    if number.is_nan() || number < 0.0 {
        let number = c.number(number);
        return Err(throw(
            c,
            WebError::ArgValueRange("strategy.highWaterMark", number),
        ));
    }
    Ok(number)
}

/// `extractSizeAlgorithm(size)`: `undefined` stands for Node's `() => 1`.
pub(crate) fn size_algorithm(c: &mut Context<'_>, size: RootId) -> Outcome {
    if is_undefined(c, size) || c.is_callable_rooted(size)? {
        return Ok(size);
    }
    Err(crate::modules::util_shared_vm::argument_type_error(
        c,
        size,
        "strategy.size",
        "function",
    )?)
}
