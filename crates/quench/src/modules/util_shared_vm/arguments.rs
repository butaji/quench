//! Node's argument validators and the coded `ERR_*` errors they throw, with the
//! received-value descriptions and the integer and range checks.

use super::*;
use crate::modules::codes::Code;
use crate::modules::node_errors_shared_vm::throw_coded_type_error;
use crate::modules::node_errors_shared_vm::ensure;

/// An argument or property name in an error message, as UTF-16 code units.
pub(crate) trait ArgName {
    fn units(&self) -> Vec<u16>;
}

impl ArgName for &str {
    fn units(&self) -> Vec<u16> {
        self.encode_utf16().collect()
    }
}

impl ArgName for &String {
    fn units(&self) -> Vec<u16> {
        self.encode_utf16().collect()
    }
}

impl ArgName for &[u16] {
    fn units(&self) -> Vec<u16> {
        self.to_vec()
    }
}

impl ArgName for &Vec<u16> {
    fn units(&self) -> Vec<u16> {
        self.to_vec()
    }
}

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
    ensure(!(valid || !context.has_property_rooted(signal, key)?), || argument_type_error(context, signal, name, "AbortSignal")?)?;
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
pub(crate) fn invalid_type<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
    expected: &str,
) -> RootedError {
    argument_type_error_with_expected(context, value, name, expected).unwrap_or_else(|error| error)
}

/// `ERR_INVALID_ARG_VALUE`: `The argument 'name' reason. Received <inspected>`, as a thrown
/// error (or the error building it raised).
pub(crate) fn invalid_value<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
    reason: &str,
) -> RootedError {
    argument_value_error(context, value, name, reason).unwrap_or_else(|error| error)
}

/// Node's `validateBoolean(value, name)`: the flag, or `ERR_INVALID_ARG_TYPE`.
pub(crate) fn validate_boolean<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
) -> Result<bool, RootedError> {
    match context
        .rooted_value(value)
        .and_then(|value| value.as_bool())
    {
        Some(flag) => Ok(flag),
        None => Err(validator_type_error(context, value, name, "boolean")?),
    }
}

/// `validateBoolean` for an optional flag: `None` when `value` is `undefined`.
pub(crate) fn validate_optional_boolean<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
) -> Result<Option<bool>, RootedError> {
    if context
        .rooted_value(value)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    validate_boolean(context, value, name).map(Some)
}

/// The `ERR_INVALID_ARG_TYPE` of a validator, with the validator's own stack frames hidden.
pub(crate) fn validator_type_error<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
    expected: &str,
) -> Result<RootedError, RootedError> {
    let error = argument_type_error(context, value, name, expected)?;
    crate::modules::net_options_shared_vm::validator_error(
        context,
        error,
        crate::modules::codes::INVALID_ARG_TYPE,
    )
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
pub(crate) fn validate_object<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
) -> Result<(), RootedError> {
    let object = context.value_type_rooted(value) == Some(quench_runtime::ValueType::Object);
    if object && !context.is_array_rooted(value)? {
        return Ok(());
    }
    Err(validator_type_error(context, value, name, "Object")?)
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

/// `ERR_INVALID_ARG_TYPE` unless `value` is an array.
pub(crate) fn validate_array<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
) -> Result<(), RootedError> {
    if context.is_array_rooted(value)? {
        return Ok(());
    }
    Err(argument_type_error(context, value, name, "Array")?)
}

/// Node's `ERR_INVALID_ARG_TYPE` for `name` holding `root`, which must be `expected`
/// (`Object` names the object type). Thrown.
pub(crate) fn argument_type_error<N: ArgName>(
    context: &mut NativeContext<'_>,
    root: RootId,
    name: N,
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
    argument_type_error_with_expected(context, root, name, &expected)
}

/// `ERR_INVALID_ARG_TYPE` with an already formatted union of accepted Node argument types.
/// Thrown.
pub(crate) fn argument_type_error_with_expected<N: ArgName>(
    context: &mut NativeContext<'_>,
    root: RootId,
    name: N,
    expected: &str,
) -> Result<RootedError, RootedError> {
    let received = argument_type_description(context, root)?;
    let name = name.units();
    let mut units = "The ".encode_utf16().collect::<Vec<_>>();
    if name.ends_with(&" argument".encode_utf16().collect::<Vec<_>>()) {
        units.extend_from_slice(&name);
    } else {
        units.push(u16::from(b'"'));
        units.extend_from_slice(&name);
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

/// Node's value error inspects the original input and caps UTF-16 presentation. Thrown.
pub(crate) fn argument_value_error<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
    reason: &str,
) -> Result<RootedError, RootedError> {
    let inspected =
        crate::modules::console_format_shared_vm::inspect(context, value, Default::default())?;
    let inspected = context.string_rooted(&inspected);
    argument_value_error_inspected(context, name, reason, inspected)
}

/// Finish a value error from an already inspected value. Callers with a proven primitive
/// presentation share the same message, truncation and coded-error construction.
pub(crate) fn argument_value_error_inspected<N: ArgName>(
    context: &mut NativeContext<'_>,
    name: N,
    reason: &str,
    inspected: RootId,
) -> Result<RootedError, RootedError> {
    const MAX_INSPECTED_VALUE_UNITS: usize = 128;
    let name = name.units();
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
    units.extend_from_slice(&name);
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

/// A string encoding: `Buffer` for raw bytes, or a canonical text encoding name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    Buffer,
    Text(&'static str),
}

impl Encoding {
    /// The name the encoding is written as: `buffer`, or the canonical name.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Buffer => "buffer",
            Self::Text(name) => name,
        }
    }
}

/// Node's encoding option: a canonical text encoding name or `buffer`.
/// Any other value is `ERR_INVALID_ARG_VALUE` for `name`, thrown.
pub(crate) fn validate_encoding<N: ArgName>(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: N,
) -> Result<Encoding, RootedError> {
    if let Some(text) = context.string_text(value)? {
        if text == "buffer" {
            return Ok(Encoding::Buffer);
        }
        if let Some(canonical) = crate::modules::buffer_codec::canonical_encoding(&text) {
            return Ok(Encoding::Text(canonical));
        }
    }
    Err(argument_value_error(context, value, name, "is invalid encoding")?)
}

/// Node's `requireNew` for a class constructor: its new target, or the `TypeError` for a call
/// without `new`. `code` is the Node code the error carries, if any.
pub(crate) fn require_new(
    context: &mut NativeContext<'_>,
    name: &str,
    code: Option<Code>,
) -> Result<RootId, RootedError> {
    if let Some(target) = context.new_target_rooted() {
        return Ok(target);
    }
    let message = format!("Class constructor {name} cannot be invoked without 'new'");
    Err(match code {
        Some(code) => throw_coded_type_error(context, code, &message),
        None => crate::modules::js::type_error(context, &message),
    })
}
