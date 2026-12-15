//! Node's argument validators and the coded `ERR_*` errors they throw, with the
//! received-value descriptions and the integer and range checks.

use super::*;

/// Shared Node AbortSignal shape validation. HasProperty observes Proxy traps
/// and inherited aborted properties; functions and null are rejected.
pub(crate) fn validate_abort_signal(
    context: &mut NativeContext<'_>,
    signal: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if context
        .rooted_value(signal)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(());
    }
    let valid = context.is_object_rooted(signal)? && !context.is_callable_rooted(signal)?;
    let key = context.string_rooted("aborted");
    if !valid || !context.has_property_rooted(signal, key)? {
        return Err(argument_type_error(context, signal, name, "AbortSignal")?);
    }
    Ok(())
}

/// Node's `validateString(value, name)`: the string's text, or `ERR_INVALID_ARG_TYPE`.
pub(crate) fn validate_string(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<String, RootedError> {
    match context.string_text(value)? {
        Some(text) => Ok(text),
        None => Err(argument_type_error(context, value, name, "string")?),
    }
}

/// Node's `validateString(value, name)` where the text is not needed: `ERR_INVALID_ARG_TYPE`
/// unless `value` is a string.
pub(crate) fn require_string(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if context.value_type_rooted(value) == Some(quench_runtime::ValueType::String) {
        return Ok(());
    }
    Err(argument_type_error(context, value, name, "string")?)
}

/// `ERR_INVALID_ARG_TYPE` with Node's formatted list of accepted types, as a thrown error
/// (or the error building it raised).
pub(crate) fn invalid_type(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
    expected: &str,
) -> RootedError {
    match argument_type_error_with_expected(context, value, name, expected) {
        Ok(error) | Err(error) => error,
    }
}

/// `ERR_INVALID_ARG_VALUE`: `The argument 'name' reason. Received <inspected>`, as a thrown
/// error (or the error building it raised).
pub(crate) fn invalid_value(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
    reason: &str,
) -> RootedError {
    match argument_value_error(context, value, name, reason) {
        Ok(error) | Err(error) => error,
    }
}

/// Node's `validateBoolean(value, name)`: the flag, or `ERR_INVALID_ARG_TYPE`.
pub(crate) fn validate_boolean(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<bool, RootedError> {
    match context
        .rooted_value(value)
        .and_then(|value| value.as_bool())
    {
        Some(flag) => Ok(flag),
        None => Err(argument_type_error(context, value, name, "boolean")?),
    }
}

/// Node's `validateNumber(value, name)`: the number, or `ERR_INVALID_ARG_TYPE`.
pub(crate) fn validate_number(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<f64, RootedError> {
    match context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    {
        Some(number) => Ok(number),
        None => Err(argument_type_error(context, value, name, "number")?),
    }
}

/// Node's `validateObject(value, name)`: a non-array object, or `ERR_INVALID_ARG_TYPE`.
/// Functions, arrays and primitives are rejected.
pub(crate) fn validate_object(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let object = context.value_type_rooted(value) == Some(quench_runtime::ValueType::Object);
    if object && !context.is_array_rooted(value)? {
        return Ok(());
    }
    Err(argument_type_error(context, value, name, "Object")?)
}

/// Node's `validateInt32(value, name)`: an integer in the `i32` range, as an `i32`.
pub(crate) fn validate_int32(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<i32, RootedError> {
    let maximum = context.number(f64::from(i32::MAX));
    let number = validate_integer(context, value, name, f64::from(i32::MIN), maximum)?;
    // `validate_integer` proved `number` is integral and within the `i32` range.
    Ok(number as i32)
}

/// Node's `validateFunction(value, name)`: a callable, or `ERR_INVALID_ARG_TYPE`.
pub(crate) fn validate_function(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if context.is_callable_rooted(value)? {
        return Ok(());
    }
    Err(argument_type_error(context, value, name, "function")?)
}

pub(crate) fn argument_type_error(
    context: &mut NativeContext<'_>,
    root: RootId,
    name: &str,
    expected: &str,
) -> Result<RootedError, RootedError> {
    argument_type_error_units(
        context,
        root,
        &name.encode_utf16().collect::<Vec<_>>(),
        expected,
    )
}

pub(crate) fn argument_type_error_units(
    context: &mut NativeContext<'_>,
    root: RootId,
    name: &[u16],
    expected: &str,
) -> Result<RootedError, RootedError> {
    // Node treats the validator's "Object" token as the object primitive type.
    let expected = if expected == "Object" {
        "of type object".to_owned()
    } else if expected.chars().next().is_some_and(char::is_uppercase) {
        format!("an instance of {expected}")
    } else {
        format!("of type {expected}")
    };
    argument_type_error_with_expected_units(context, root, name, &expected)
}

/// Already formatted union of accepted Node argument types.
pub(crate) fn argument_type_error_with_expected(
    context: &mut NativeContext<'_>,
    root: RootId,
    name: &str,
    expected: &str,
) -> Result<RootedError, RootedError> {
    argument_type_error_with_expected_units(
        context,
        root,
        &name.encode_utf16().collect::<Vec<_>>(),
        expected,
    )
}

pub(crate) fn argument_type_error_with_expected_units(
    context: &mut NativeContext<'_>,
    root: RootId,
    name: &[u16],
    expected: &str,
) -> Result<RootedError, RootedError> {
    let received = argument_type_description(context, root)?;
    let mut units = "The ".encode_utf16().collect::<Vec<_>>();
    if name.ends_with(&" argument".encode_utf16().collect::<Vec<_>>()) {
        units.extend_from_slice(name);
    } else {
        units.push(u16::from(b'"'));
        units.extend_from_slice(name);
        units.extend(
            if name.contains(&u16::from(b'.')) {
                "\" property"
            } else {
                "\" argument"
            }
            .encode_utf16(),
        );
    }
    units.extend(format!(" must be {expected}. Received {received}").encode_utf16());
    let error = context.type_error_rooted("")?;
    let message = context.string_units_rooted(&units);
    context.assign_named_property_rooted(error, "message", message)?;
    crate::modules::node_errors_shared_vm::decorate_argument_type(context, error)?;
    Ok(context.throw(error))
}

/// Node's value error inspects the original input and caps UTF-16 presentation.
pub(crate) fn argument_value_error(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
    reason: &str,
) -> Result<RootedError, RootedError> {
    argument_value_error_units(
        context,
        value,
        &name.encode_utf16().collect::<Vec<_>>(),
        reason,
    )
}

pub(crate) fn argument_value_error_units(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &[u16],
    reason: &str,
) -> Result<RootedError, RootedError> {
    let inspected =
        crate::modules::console_format_shared_vm::inspect(context, value, Default::default())?;
    let inspected = context.string_rooted(&inspected);
    argument_value_error_inspected_units(context, name, reason, inspected)
}

/// Finish a value error from an already inspected value. Callers with a proven primitive
/// presentation share the same message, truncation and coded-error construction.
pub(crate) fn argument_value_error_inspected_units(
    context: &mut NativeContext<'_>,
    name: &[u16],
    reason: &str,
    inspected: RootId,
) -> Result<RootedError, RootedError> {
    const MAX_INSPECTED_VALUE_UNITS: usize = 128;
    let mut detail = context
        .string_code_units(inspected)?
        .ok_or_else(|| RootedError::host("inspect returned a non-string"))?;
    if detail.len() > MAX_INSPECTED_VALUE_UNITS {
        detail.truncate(MAX_INSPECTED_VALUE_UNITS);
        detail.extend("...".encode_utf16());
    }
    let kind = if name.contains(&u16::from(b'.')) {
        "property"
    } else {
        "argument"
    };
    let mut units = format!("The {kind} '").encode_utf16().collect::<Vec<_>>();
    units.extend_from_slice(name);
    units.extend(format!("' {reason}. Received ").encode_utf16());
    units.extend(detail);
    let message = context.string_units_rooted(&units);
    let error = context.type_error_rooted("")?;
    let key = context.string_rooted("message");
    context.set_property_rooted(error, key, message, error)?;
    crate::modules::node_errors_shared_vm::decorate_type_error(
        context,
        error,
        crate::modules::codes::INVALID_ARG_VALUE,
    )?;
    Ok(context.throw(error))
}

/// Shared Node received-type description for coded argument and port errors.
pub(crate) fn argument_type_description(
    context: &mut NativeContext<'_>,
    root: RootId,
) -> Result<String, RootedError> {
    let value = context
        .rooted_value(root)
        .ok_or_else(|| RootedError::host("invalid argument root"))?;
    let received = if value.is_undefined() {
        "undefined".to_owned()
    } else if value.is_null() {
        "null".to_owned()
    } else if value.as_bool().is_some() {
        format!("type boolean ({})", context.to_string(root)?)
    } else if value.as_number().is_some() {
        format!("type number ({})", context.to_string(root)?)
    } else if let Some(text) = context.string_text(root)? {
        format!(
            "type string ('{}')",
            text.replace('\\', "\\\\").replace('\'', "\\'")
        )
    } else if context.is_symbol_rooted(root)? {
        symbol_description(context, root)?
    } else if context.is_callable_rooted(root)? {
        let key = context.string_rooted("name");
        let name = context.get_property_rooted(root, key)?;
        format!("function {}", context.to_string(name)?)
    } else if context.is_object_rooted(root)? {
        object_description(context, root)?
    } else {
        format!("type bigint ({}n)", context.to_string(root)?)
    };
    Ok(received)
}

/// `type symbol (String(symbol))`, the symbol converted by the global `String`.
fn symbol_description(
    context: &mut NativeContext<'_>,
    root: RootId,
) -> Result<String, RootedError> {
    let global = context.global_root()?;
    let key = context.string_rooted("String");
    let string = context.get_property_rooted(global, key)?;
    let undefined = context.undefined();
    let text = context.call_rooted(string, undefined, &[root])?;
    Ok(format!("type symbol ({})", context.to_string(text)?))
}

/// An object named by its constructor, or inspected shallowly when it has none.
fn object_description(
    context: &mut NativeContext<'_>,
    root: RootId,
) -> Result<String, RootedError> {
    let key = context.string_rooted("constructor");
    let constructor = context.get_property_rooted(root, key)?;
    let name = context.string_rooted("name");
    if !context.truthy_rooted(constructor)? {
        let shallow = crate::modules::console_format_shared_vm::Options {
            depth: Some(-1.0),
            ..Default::default()
        };
        return crate::modules::console_format_shared_vm::inspect(context, root, shallow);
    }
    let constructor = context.get_property_rooted(root, key)?;
    if !context.has_property_rooted(constructor, name)? {
        return Ok("an instance of Object".to_owned());
    }
    let constructor = context.get_property_rooted(root, key)?;
    let name = context.get_property_rooted(constructor, name)?;
    Ok(format!("an instance of {}", context.to_string(name)?))
}

/// `ERR_OUT_OF_RANGE`: `The value of "name" is out of range. It must be range. Received value`.
pub(crate) fn out_of_range_error(
    context: &mut NativeContext<'_>,
    name: &str,
    range: &str,
    value: RootId,
) -> Result<RootedError, RootedError> {
    let received = range_error_received(context, value)?;
    let error = context.range_error_rooted(&format!(
        "The value of \"{name}\" is out of range. It must be {range}. Received {received}"
    ))?;
    crate::modules::node_errors_shared_vm::decorate_range_error(
        context,
        error,
        crate::modules::codes::OUT_OF_RANGE,
    )?;
    Ok(context.throw(error))
}

/// ERR_OUT_OF_RANGE rendering shares Node inspection and integer separators.
pub(crate) fn range_error_received(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<String, RootedError> {
    if let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    {
        return number_received(context, value, number);
    }
    let text =
        crate::modules::console_format_shared_vm::inspect(context, value, Default::default())?;
    if context.is_object_rooted(value)? {
        return Ok(text);
    }
    Ok(grouped_bigint(&text).unwrap_or(text))
}

/// A number's text: `-0` for negative zero, and digit groups past `u32::MAX + 1`.
fn number_received(
    context: &mut NativeContext<'_>,
    value: RootId,
    number: f64,
) -> Result<String, RootedError> {
    let text = context.to_string(value)?;
    if number == 0.0 && number.is_sign_negative() {
        return Ok("-0".to_owned());
    }
    if number.fract() == 0.0 && number.abs() > f64::from(u32::MAX) + 1.0 {
        return Ok(integer_separators(&text));
    }
    Ok(text)
}

/// A bigint literal past `u32::MAX + 1`, its digits grouped; any other text is `None`.
fn grouped_bigint(text: &str) -> Option<String> {
    let integer = text.strip_suffix('n')?;
    let magnitude = integer.strip_prefix('-').unwrap_or(integer);
    let boundary = (u32::MAX as u64 + 1).to_string();
    let beyond = magnitude.len() > boundary.len()
        || (magnitude.len() == boundary.len() && magnitude > boundary.as_str());
    beyond.then(|| format!("{}n", integer_separators(integer)))
}

/// Digits per `_` in Node's integer separators.
const NODE_DIGITS_PER_SEPARATOR: usize = 3;

fn integer_separators(text: &str) -> String {
    let start = usize::from(text.starts_with('-'));
    let mut result = String::with_capacity(text.len() + text.len() / NODE_DIGITS_PER_SEPARATOR);
    for (index, character) in text.char_indices() {
        if index > start && (text.len() - index).is_multiple_of(NODE_DIGITS_PER_SEPARATOR) {
            result.push('_');
        }
        result.push(character);
    }
    result
}

/// `validateInteger(value, name, minimum, maximum)` with a numeric maximum.
pub(crate) fn validate_integer_in(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
    minimum: f64,
    maximum: f64,
) -> Result<f64, RootedError> {
    let maximum = context.number(maximum);
    validate_integer(context, value, name, minimum, maximum)
}

/// Node integer validators reject coercion of the value, then compare original bounds.
pub(crate) fn validate_integer(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
    minimum: f64,
    maximum: RootId,
) -> Result<f64, RootedError> {
    let Some(number) = context.rooted_value(value).and_then(|v| v.as_number()) else {
        return Err(argument_type_error(context, value, name, "number")?);
    };
    let requirement = if !number.is_finite() || number.fract() != 0.0 {
        Some("an integer".to_owned())
    } else if number < minimum || context.greater_than_rooted(value, maximum)? {
        Some(format!(
            ">= {minimum} && <= {}",
            context.to_string(maximum)?
        ))
    } else {
        None
    };
    if let Some(requirement) = requirement {
        let received = range_error_received(context, value)?;
        let error = context.range_error_rooted(&format!(
            "The value of \"{name}\" is out of range. It must be {requirement}. Received {received}"
        ))?;
        crate::modules::node_errors_shared_vm::decorate_range_error(
            context,
            error,
            crate::modules::codes::OUT_OF_RANGE,
        )?;
        return Err(context.throw(error));
    }
    Ok(number)
}
