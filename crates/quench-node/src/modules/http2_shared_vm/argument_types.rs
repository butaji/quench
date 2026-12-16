//! The argument-type expectations `ERR_INVALID_ARG_TYPE` lists, and the assertion that uses them.

use super::*;

/// Node's `assertIsObject(value, name, types)`: undefined or a non-array object.
pub(super) fn assert_is_object(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    types: &str,
) -> Result<(), RootedError> {
    if is_undefined(c, value) {
        return Ok(());
    }
    if !c.is_object_rooted(value)? || c.is_callable_rooted(value)? || c.is_array_rooted(value)? {
        let expected = types_expectation(types);
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c, value, name, &expected,
            )?,
        );
    }
    Ok(())
}

/// The type names `ERR_INVALID_ARG_TYPE` lists as `of type` (its `kTypes`).
const PRIMITIVE_TYPES: [&str; 9] = [
    "string", "function", "number", "object", "Function", "Object", "boolean", "bigint", "symbol",
];

/// The phrase `ERR_INVALID_ARG_TYPE` describes a comma-separated list of accepted types
/// with (`invalidArgTypeHelper`): primitive types, then classes, `Object` last among them.
pub(super) fn types_expectation(types: &str) -> String {
    let (mut primitives, mut classes) = partition_types(types);
    if !classes.is_empty() {
        if let Some(position) = primitives.iter().position(|kind| kind == "object") {
            primitives.remove(position);
            classes.push("Object".to_owned());
        }
    }
    match (primitives.is_empty(), classes.is_empty()) {
        (false, true) => format!("{} {}", one_of(&primitives), join_types(&primitives)),
        (true, _) => format!("an instance of {}", join_types(&classes)),
        (false, false) => format!(
            "{} {} or an instance of {}",
            one_of(&primitives),
            join_types(&primitives),
            join_types(&classes)
        ),
    }
}

/// Splits a comma-separated type list into its primitive names, lowercased, and its classes.
fn partition_types(types: &str) -> (Vec<String>, Vec<String>) {
    let mut primitives: Vec<String> = Vec::new();
    let mut classes: Vec<String> = Vec::new();
    for kind in types.split(',') {
        if PRIMITIVE_TYPES.contains(&kind) {
            primitives.push(kind.to_lowercase());
        } else {
            classes.push(kind.to_owned());
        }
    }
    (primitives, classes)
}

/// The items as an English list: `a`, `a or b`, or `a, b, or c`.
fn join_types(items: &[String]) -> String {
    match items {
        [one] => one.clone(),
        [first, second] => format!("{first} or {second}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
        [] => String::new(),
    }
}

/// The lead-in `ERR_INVALID_ARG_TYPE` gives a list of several types.
fn one_of(items: &[String]) -> &'static str {
    if items.len() > 1 {
        "one of type"
    } else {
        "of type"
    }
}
