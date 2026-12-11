//! The `expected` of a thrown value: a regular expression, an error class, a validation
//! function, or an object of properties. `expectedException` and `hasMatchingError` check it.
use super::comparison::regexp_matches;
use super::error_object::{assertion_error, fail_with};
use super::{Invocation, cache, cached, is_object_like};
use crate::modules::console_format_shared_vm::{self as format, Options};
use crate::modules::js::{Context, get, is_undefined, put};
use crate::modules::util_comparisons_shared_vm::{self as comparisons, Mode};
use quench_runtime::{RootId, RootedError, ValueType};

/// A failed expectation: the message it reports, and whether that message was generated.
struct Unmet {
    message: RootId,
    generated: bool,
}

/// `expectedException`: `expected` as a regular expression, a validation object or error,
/// an error class, or a validation function.
pub(super) fn expected_exception(
    c: &mut Context<'_>,
    call: Invocation,
    actual: RootId,
    expected: RootId,
    message: RootId,
) -> Result<(), RootedError> {
    let unmet = if c.is_callable_rooted(expected)? {
        expected_function(c, actual, expected, message)?
    } else if c.has_builtin_brand_rooted(expected, quench_runtime::BuiltinBrand::RegExp)? {
        expected_regexp(c, actual, expected, message)?
    } else if !c.is_object_rooted(actual)? {
        return Err(primitive_mismatch(c, call, actual, expected, message)?);
    } else {
        return expected_properties(c, call, actual, expected, message);
    };
    let Some(Unmet { message, generated }) = unmet else {
        return Ok(());
    };
    let error = assertion_error(c, actual, expected, call.assertion.name(), message, call)?;
    let generated = c.boolean(generated);
    put(c, error, "generatedMessage", generated)?;
    Err(c.throw(error))
}

/// `expected` is a regular expression: the actual value's text must match it.
fn expected_regexp(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    message: RootId,
) -> Result<Option<Unmet>, RootedError> {
    let text = string_of(c, actual)?;
    if regexp_matches(c, expected, text)? {
        return Ok(None);
    }
    if c.truthy_rooted(message)? {
        return Ok(Some(Unmet {
            message,
            generated: false,
        }));
    }
    let pattern = format::inspect(c, expected, Options::default())?;
    let input = format::inspect(c, text, Options::default())?;
    let message = c.string_rooted(&format!(
        "The input did not match the regular expression {pattern}. Input:\n\n{input}\n"
    ));
    Ok(Some(Unmet {
        message,
        generated: true,
    }))
}

/// A primitive thrown value against an expected object: the `deepStrictEqual` failure, under
/// the assertion's operator.
fn primitive_mismatch(
    c: &mut Context<'_>,
    call: Invocation,
    actual: RootId,
    expected: RootId,
    message: RootId,
) -> Result<RootedError, RootedError> {
    let error = assertion_error(c, actual, expected, "deepStrictEqual", message, call)?;
    let operator = c.string_rooted(call.assertion.name());
    put(c, error, "operator", operator)?;
    Ok(c.throw(error))
}

/// `expected` is an object of properties (or an error): each of its keys must deep-equal the
/// actual value's, a string matched by a regular expression value excepted.
fn expected_properties(
    c: &mut Context<'_>,
    call: Invocation,
    actual: RootId,
    expected: RootId,
    message: RootId,
) -> Result<(), RootedError> {
    let keys = expected_keys(c, expected)?;
    for &key in &keys {
        let actual_value = c.get_property_rooted(actual, key)?;
        let expected_value = c.get_property_rooted(expected, key)?;
        if pattern_matches(c, actual_value, expected_value)? {
            continue;
        }
        let present = c.has_property_rooted(actual, key)?;
        if !present || !comparisons::deep_equal(c, actual_value, expected_value, Mode::Strict)? {
            return Err(property_mismatch(
                c,
                call,
                (actual, expected),
                &keys,
                message,
            )?);
        }
    }
    Ok(())
}

/// The keys an object expectation compares: its enumerable own keys, or an error's `name` and
/// `message`.
fn expected_keys(c: &mut Context<'_>, expected: RootId) -> Result<Vec<RootId>, RootedError> {
    let mut keys = c.enumerable_own_keys_rooted(expected, false, true)?;
    if c.is_error_rooted(expected)? {
        keys.push(c.string_rooted("name"));
        keys.push(c.string_rooted("message"));
    } else if keys.is_empty() {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            expected,
            "error",
            "may not be an empty object",
        )?);
    }
    Ok(keys)
}

/// A string property that its expected property's regular expression matches.
fn pattern_matches(
    c: &mut Context<'_>,
    actual_value: RootId,
    expected_value: RootId,
) -> Result<bool, RootedError> {
    Ok(c.value_type_rooted(actual_value) == Some(ValueType::String)
        && c.has_builtin_brand_rooted(expected_value, quench_runtime::BuiltinBrand::RegExp)?
        && regexp_matches(c, expected_value, actual_value)?)
}

/// A property that differs: the given message, else the assertion's `deepStrictEqual` failure
/// over the compared keys of both objects.
fn property_mismatch(
    c: &mut Context<'_>,
    call: Invocation,
    (actual, expected): (RootId, RootId),
    keys: &[RootId],
    message: RootId,
) -> Result<RootedError, RootedError> {
    if c.truthy_rooted(message)? {
        return fail_with(c, actual, expected, call.assertion.name(), message, call);
    }
    let left = comparison(c, actual, keys, None)?;
    let right = comparison(c, expected, keys, Some(actual))?;
    let undefined = c.undefined();
    let error = assertion_error(c, left, right, "deepStrictEqual", undefined, call)?;
    put(c, error, "actual", actual)?;
    put(c, error, "expected", expected)?;
    let operator = c.string_rooted(call.assertion.name());
    put(c, error, "operator", operator)?;
    Ok(c.throw(error))
}

/// `expected` is a function: an error class is checked by instance, a validation function by
/// its result.
fn expected_function(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    message: RootId,
) -> Result<Option<Unmet>, RootedError> {
    let prototype = get(c, expected, "prototype")?;
    if !is_undefined(c, prototype) && instance_of(c, actual, expected)? {
        return Ok(None);
    }
    let global = c.global_root()?;
    let error_class = get(c, global, "Error")?;
    if is_error_class(c, expected, error_class)? {
        error_class_unmet(c, actual, expected, message).map(Some)
    } else {
        validator_unmet(c, actual, expected, message)
    }
}

/// `expected` is an error class the actual value is not an instance of.
fn error_class_unmet(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    message: RootId,
) -> Result<Unmet, RootedError> {
    if c.truthy_rooted(message)? {
        return Ok(Unmet {
            message,
            generated: false,
        });
    }
    let expected_name = get(c, expected, "name")?;
    let expected_name = c.to_string(expected_name)?;
    let received = received_class(c, actual, &expected_name)?;
    let text = format!(
        "The error is expected to be an instance of \"{expected_name}\". Received {received}"
    );
    Ok(Unmet {
        message: c.string_rooted(&text),
        generated: true,
    })
}

/// What an error class expectation received: the actual error's class, or the inspected value
/// when it is not an error.
fn received_class(
    c: &mut Context<'_>,
    actual: RootId,
    expected_name: &str,
) -> Result<String, RootedError> {
    if !c.is_error_rooted(actual)? {
        let shallow = Options {
            depth: Some(-1.0),
            ..Options::default()
        };
        return Ok(format!("\"{}\"", format::inspect(c, actual, shallow)?));
    }
    let constructor = get(c, actual, "constructor")?;
    let constructor_name = if is_object_like(c, constructor) {
        get(c, constructor, "name")?
    } else {
        c.undefined()
    };
    let name = if c.truthy_rooted(constructor_name)? {
        constructor_name
    } else {
        get(c, actual, "name")?
    };
    let name = c.to_string(name)?;
    let mut text = if name == expected_name {
        "an error with identical name but a different prototype.".to_owned()
    } else {
        format!("\"{name}\"")
    };
    let actual_message = get(c, actual, "message")?;
    if c.truthy_rooted(actual_message)? {
        text += &format!("\n\nError message:\n\n{}", c.to_string(actual_message)?);
    }
    Ok(text)
}

/// `expected` is a validation function: it must return `true` for the actual value.
fn validator_unmet(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    message: RootId,
) -> Result<Option<Unmet>, RootedError> {
    let receiver = c.object_rooted()?;
    let result = c.call_rooted(expected, receiver, &[actual])?;
    if c.rooted_value(result).and_then(|value| value.as_bool()) == Some(true) {
        return Ok(None);
    }
    if c.truthy_rooted(message)? {
        return Ok(Some(Unmet {
            message,
            generated: false,
        }));
    }
    let name = get(c, expected, "name")?;
    let name = c.to_string(name)?;
    let name = if name.is_empty() {
        String::new()
    } else {
        format!("\"{name}\" ")
    };
    let received = format::inspect(c, result, Options::default())?;
    let mut text = format!(
        "The {name}validation function is expected to return \"true\". Received {received}"
    );
    if c.is_error_rooted(actual)? {
        let shown = c.to_string(actual)?;
        text += &format!("\n\nCaught error:\n\n{shown}");
    }
    Ok(Some(Unmet {
        message: c.string_rooted(&text),
        generated: true,
    }))
}

/// `value instanceof class`, false for a primitive.
fn instance_of(c: &mut Context<'_>, value: RootId, class: RootId) -> Result<bool, RootedError> {
    if !is_object_like(c, value) {
        return Ok(false);
    }
    c.instance_of_rooted(value, class)
}

/// `ObjectPrototypeIsPrototypeOf(Error, expected)` or `expected === Error`'s subclass check.
fn is_error_class(
    c: &mut Context<'_>,
    expected: RootId,
    error_class: RootId,
) -> Result<bool, RootedError> {
    let mut prototype = c.prototype_rooted(expected)?;
    while is_object_like(c, prototype) {
        if c.strict_equal_rooted(prototype, error_class)? {
            return Ok(true);
        }
        prototype = c.prototype_rooted(prototype)?;
    }
    Ok(false)
}

fn string_of(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let string = get(c, global, "String")?;
    let undefined = c.undefined();
    c.call_rooted(string, undefined, &[value])
}

/// `new Comparison(object, keys, actual)`: the compared keys, with a matching regular
/// expression replaced by the actual string.
fn comparison(
    c: &mut Context<'_>,
    object: RootId,
    keys: &[RootId],
    actual: Option<RootId>,
) -> Result<RootId, RootedError> {
    let class = comparison_class(c)?;
    let prototype = get(c, class, "prototype")?;
    let result = c.object_rooted()?;
    c.set_prototype_rooted(result, prototype)?;
    for &key in keys {
        if !c.has_property_rooted(object, key)? {
            continue;
        }
        let value = c.get_property_rooted(object, key)?;
        let value = match actual {
            Some(actual) => compared_value(c, actual, key, value)?,
            None => value,
        };
        c.set_property_rooted(result, key, value, result)?;
    }
    Ok(result)
}

/// The `Comparison` constructor, built once.
fn comparison_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let class_key = "\0builtin:assert/Comparison";
    if let Some(class) = cached(c, class_key) {
        return Ok(class);
    }
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("consoleNoop"),
        "Comparison",
    )?;
    cache(c, class_key, class)?;
    Ok(class)
}

/// The actual string property when `value`, a regular expression, matches it; else `value`.
fn compared_value(
    c: &mut Context<'_>,
    actual: RootId,
    key: RootId,
    value: RootId,
) -> Result<RootId, RootedError> {
    let actual_value = c.get_property_rooted(actual, key)?;
    if c.value_type_rooted(actual_value) == Some(ValueType::String)
        && c.has_builtin_brand_rooted(value, quench_runtime::BuiltinBrand::RegExp)?
        && regexp_matches(c, value, actual_value)?
    {
        Ok(actual_value)
    } else {
        Ok(value)
    }
}

/// `hasMatchingError`.
pub(super) fn has_matching_error(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
) -> Result<bool, RootedError> {
    if !c.is_callable_rooted(expected)? {
        if c.has_builtin_brand_rooted(expected, quench_runtime::BuiltinBrand::RegExp)? {
            let text = string_of(c, actual)?;
            return regexp_matches(c, expected, text);
        }
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                expected,
                "expected",
                "of type function or an instance of RegExp",
            )?,
        );
    }
    let prototype = get(c, expected, "prototype")?;
    if !is_undefined(c, prototype) && instance_of(c, actual, expected)? {
        return Ok(true);
    }
    let global = c.global_root()?;
    let error_class = get(c, global, "Error")?;
    if is_error_class(c, expected, error_class)? {
        return Ok(false);
    }
    let receiver = c.object_rooted()?;
    let result = c.call_rooted(expected, receiver, &[actual])?;
    Ok(c.rooted_value(result).and_then(|value| value.as_bool()) == Some(true))
}
