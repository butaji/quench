//! Errors thrown by the zlib module and the argument validators that raise them.

use crate::modules::js::{Context, Outcome, get, is_undefined};
use quench_runtime::{BuiltinBrand, RootId, RootedError, ValueType};

use super::tables::INTERNAL_ASSERTION_NOTE;

// ---------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------

pub(super) fn thrown(c: &mut Context<'_>, built: Result<RootId, RootedError>) -> RootedError {
    match built {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

pub(super) fn range_error(c: &mut Context<'_>, message: &str, code: &'static str) -> Outcome {
    let error = c.range_error_rooted(message)?;
    crate::modules::node_errors_shared_vm::decorate_range_error(c, error, code)?;
    Ok(error)
}

pub(super) fn plain_error(c: &mut Context<'_>, message: &str, code: &'static str) -> Outcome {
    let error = c.error_rooted(message)?;
    crate::modules::node_errors_shared_vm::decorate_error(c, error, code)?;
    Ok(error)
}

/// `ERR_OUT_OF_RANGE(name, range, value)`.
pub(super) fn out_of_range(
    c: &mut Context<'_>,
    name: &str,
    range: &str,
    value: RootId,
) -> RootedError {
    let built =
        crate::modules::util_shared_vm::range_error_received(c, value).and_then(|received| {
            let message = format!(
                "The value of \"{name}\" is out of range. It must be {range}. Received {received}"
            );
            range_error(c, &message, crate::modules::codes::OUT_OF_RANGE)
        });
    thrown(c, built)
}

pub(super) fn invalid_type(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    expected: &str,
) -> RootedError {
    match crate::modules::util_shared_vm::argument_type_error_with_expected(
        c, value, name, expected,
    ) {
        Ok(error) | Err(error) => error,
    }
}

/// `assert(value, message)` from internal/assert: `ERR_INTERNAL_ASSERTION`.
pub(super) fn internal_assertion(c: &mut Context<'_>, message: Option<&str>) -> RootedError {
    let text = match message {
        Some(message) => format!("{message}\n{INTERNAL_ASSERTION_NOTE}"),
        None => INTERNAL_ASSERTION_NOTE.to_owned(),
    };
    let built = plain_error(c, &text, crate::modules::codes::INTERNAL_ASSERTION);
    thrown(c, built)
}

// ---------------------------------------------------------------------------------------
// Validators
// ---------------------------------------------------------------------------------------

/// `checkFiniteNumber(value, name)`: the number, or `None` for `undefined` and `NaN`.
pub(super) fn finite_number(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<Option<f64>, RootedError> {
    if is_undefined(c, value) {
        return Ok(None);
    }
    let Some(number) = c.rooted_value(value).and_then(|value| value.as_number()) else {
        return Err(invalid_type(c, value, name, "of type number"));
    };
    if number.is_finite() {
        Ok(Some(number))
    } else if number.is_nan() {
        Ok(None)
    } else {
        Err(out_of_range(c, name, "a finite number", value))
    }
}

/// `checkRangesOrGetDefault(value, name, lower, upper, default)`.
pub(super) fn in_range_or(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    (lower, upper): (f64, f64),
    default: f64,
) -> Result<f64, RootedError> {
    match finite_number(c, value, name)? {
        None => Ok(default),
        Some(number) if number < lower || number > upper => Err(out_of_range(
            c,
            name,
            &format!(">= {lower} and <= {upper}"),
            value,
        )),
        Some(number) => Ok(number),
    }
}

pub(super) fn option_in_range(
    c: &mut Context<'_>,
    options: RootId,
    member: &str,
    bounds: (f64, f64),
    default: f64,
) -> Result<f64, RootedError> {
    let value = get(c, options, member)?;
    in_range_or(c, value, &format!("options.{member}"), bounds, default)
}

pub(super) fn require_function(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if c.is_callable_rooted(value)? {
        Ok(())
    } else {
        Err(invalid_type(c, value, name, "of type function"))
    }
}

pub(super) fn brand(
    c: &mut Context<'_>,
    value: RootId,
    brand: BuiltinBrand,
) -> Result<bool, RootedError> {
    c.has_builtin_brand_rooted(value, brand)
}

pub(super) fn is_function(c: &Context<'_>, value: RootId) -> bool {
    matches!(c.value_type_rooted(value), Some(ValueType::Function))
}
