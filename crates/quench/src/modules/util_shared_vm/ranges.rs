//! Node's `ERR_OUT_OF_RANGE` errors, the received-value rendering they share, and the integer
//! range validators.

use super::*;
use crate::modules::node_errors_shared_vm::{decorate_range_error, hide_range_error};

/// How an `ERR_OUT_OF_RANGE` is presented: with the validator's own stack frames hidden or
/// shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decoration {
    Shown,
    Hidden,
}

/// `ERR_OUT_OF_RANGE` with `message`, thrown.
pub(crate) fn out_of_range_message(
    context: &mut NativeContext<'_>,
    message: &str,
    decoration: Decoration,
) -> RootedError {
    let built = (|| -> Result<RootedError, RootedError> {
        let error = context.range_error_rooted(message)?;
        decorate_range_error(context, error, crate::modules::codes::OUT_OF_RANGE)?;
        if decoration == Decoration::Hidden {
            hide_range_error(context, error, crate::modules::codes::OUT_OF_RANGE)?;
        }
        Ok(context.throw(error))
    })();
    match built {
        Ok(error) | Err(error) => error,
    }
}

/// `ERR_OUT_OF_RANGE`: `The value of "name" is out of range. It must be range. Received value`,
/// thrown.
pub(crate) fn out_of_range(
    context: &mut NativeContext<'_>,
    name: &str,
    range: &str,
    value: RootId,
    decoration: Decoration,
) -> RootedError {
    match range_error_received(context, value) {
        Ok(received) => out_of_range_message(
            context,
            &format!(
                "The value of \"{name}\" is out of range. It must be {range}. Received {received}"
            ),
            decoration,
        ),
        Err(error) => error,
    }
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
        return Err(out_of_range(
            context,
            name,
            &requirement,
            value,
            Decoration::Shown,
        ));
    }
    Ok(number)
}
