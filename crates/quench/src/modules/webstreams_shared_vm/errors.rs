//! The coded errors the module raises, and the errors' construction.

use super::*;
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::util_shared_vm::{argument_type_error, argument_value_error};

/// The coded errors the module raises.
pub(crate) enum WebError<'a> {
    /// `ERR_INVALID_STATE.TypeError`.
    InvalidState(&'a str),
    /// `ERR_INVALID_STATE.RangeError`.
    InvalidStateRange(&'a str),
    /// `ERR_INVALID_THIS`, naming the interface.
    InvalidThis(&'a str),
    IllegalConstructor,
    /// `ERR_MISSING_OPTION`.
    MissingOption(&'a str),
    /// `ERR_INVALID_ARG_VALUE(name, value)`.
    ArgValue(&'a str, RootId),
    /// `ERR_INVALID_ARG_VALUE(name, value, reason)`.
    ArgValueBecause(&'a str, RootId, &'a str),
    /// `ERR_INVALID_ARG_VALUE.RangeError(name, value)`.
    ArgValueRange(&'a str, RootId),
    /// `ERR_INVALID_ARG_TYPE(name, expected, value)`, `expected` as Node's validators name it.
    ArgType(&'a str, &'a str, RootId),
    /// `ERR_OUT_OF_RANGE(name, range, value)`.
    OutOfRange(&'a str, &'a str, RootId),
    /// `ERR_ARG_NOT_ITERABLE(value)`.
    NotIterable(RootId),
}

/// The error value, as `new ERR_*()` makes it.
pub(crate) fn create_error(c: &mut Context<'_>, error: WebError<'_>) -> Outcome {
    match error {
        WebError::InvalidState(message) => coded(
            c,
            &format!("Invalid state: {message}"),
            crate::modules::codes::INVALID_STATE,
            false,
        ),
        WebError::InvalidStateRange(message) => coded(
            c,
            &format!("Invalid state: {message}"),
            crate::modules::codes::INVALID_STATE,
            true,
        ),
        WebError::InvalidThis(name) => coded(
            c,
            &format!("Value of \"this\" must be of type {name}"),
            crate::modules::codes::INVALID_THIS,
            false,
        ),
        WebError::IllegalConstructor => coded(
            c,
            "Illegal constructor",
            crate::modules::codes::ILLEGAL_CONSTRUCTOR,
            false,
        ),
        WebError::MissingOption(name) => coded(
            c,
            &format!("{name} is required"),
            crate::modules::codes::MISSING_OPTION,
            false,
        ),
        argument => create_argument_error(c, argument),
    }
}

/// The argument failures: `ERR_INVALID_ARG_VALUE`, `ERR_INVALID_ARG_TYPE`, `ERR_OUT_OF_RANGE`
/// and `ERR_ARG_NOT_ITERABLE`.
fn create_argument_error(c: &mut Context<'_>, error: WebError<'_>) -> Outcome {
    match error {
        WebError::ArgValue(name, value) => {
            caught(argument_value_error(c, value, name, "is invalid")?)
        }
        WebError::ArgValueBecause(name, value, reason) => {
            caught(argument_value_error(c, value, name, reason)?)
        }
        WebError::ArgValueRange(name, value) => arg_value_range(c, name, value),
        WebError::ArgType(name, expected, value) => {
            caught(argument_type_error(c, value, name, expected)?)
        }
        WebError::OutOfRange(name, range, value) => out_of_range(c, name, range, value),
        WebError::NotIterable(value) => not_iterable(c, value),
        WebError::InvalidState(_)
        | WebError::InvalidStateRange(_)
        | WebError::InvalidThis(_)
        | WebError::IllegalConstructor
        | WebError::MissingOption(_) => unreachable!("create_error makes the coded errors"),
    }
}

/// `ERR_INVALID_ARG_VALUE.RangeError(name, value)`: the value error's message, as a range error.
fn arg_value_range(c: &mut Context<'_>, name: &str, value: RootId) -> Outcome {
    let thrown = caught(argument_value_error(c, value, name, "is invalid")?)?;
    let message = get(c, thrown, "message")?;
    let message = c.to_string(message)?;
    coded(c, &message, crate::modules::codes::INVALID_ARG_VALUE, true)
}

/// `ERR_OUT_OF_RANGE(name, range, value)`.
fn out_of_range(c: &mut Context<'_>, name: &str, range: &str, value: RootId) -> Outcome {
    let received = crate::modules::util_shared_vm::range_error_received(c, value)?;
    let message =
        format!("The value of \"{name}\" is out of range. It must be {range}. Received {received}");
    coded(c, &message, crate::modules::codes::OUT_OF_RANGE, true)
}

/// `ERR_ARG_NOT_ITERABLE(value)`: the inspected value must be iterable.
fn not_iterable(c: &mut Context<'_>, value: RootId) -> Outcome {
    let text = crate::modules::console_format_shared_vm::inspect(c, value, Default::default())?;
    coded(
        c,
        &format!("{text} must be iterable"),
        crate::modules::codes::ARG_NOT_ITERABLE,
        false,
    )
}

/// The coded error `message` with `code`: a `RangeError` when `range`, else a `TypeError`.
fn coded(c: &mut Context<'_>, message: &str, code: Code, range: bool) -> Outcome {
    use crate::modules::node_errors_shared_vm::{decorate_range_error, decorate_type_error};
    if range {
        let error = c.range_error_rooted(message)?;
        decorate_range_error(c, error, code)?;
        Ok(error)
    } else {
        let error = c.type_error_rooted(message)?;
        decorate_type_error(c, error, code)?;
        Ok(error)
    }
}

pub(crate) fn throw(c: &mut Context<'_>, error: WebError<'_>) -> RootedError {
    match create_error(c, error) {
        Ok(value) => c.throw(value),
        Err(error) => error,
    }
}

/// The value a thrown error carries.
pub(crate) fn caught(error: RootedError) -> Outcome {
    match error.exception {
        Some(value) => Ok(value),
        None => Err(error),
    }
}

/// One of the shared release errors, made once (Node's `lazyReadableReleasedError` and
/// friends).
pub(crate) fn released_error(c: &mut Context<'_>, member: &str, message: &str) -> Outcome {
    let intrinsics = intrinsics(c)?;
    let cached = get(c, intrinsics, member)?;
    if !is_undefined(c, cached) {
        return Ok(cached);
    }
    let error = create_error(c, WebError::InvalidState(message))?;
    put(c, intrinsics, member, error)?;
    Ok(error)
}
