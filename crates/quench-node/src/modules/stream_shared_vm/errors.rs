//! The coded errors the stream family raises, with Node's codes, classes and messages.

use crate::modules::codes::{
    INVALID_RETURN_VALUE, METHOD_NOT_IMPLEMENTED, MISSING_ARGS, MULTIPLE_CALLBACK,
    STREAM_ALREADY_FINISHED, STREAM_CANNOT_PIPE, STREAM_DESTROYED, STREAM_NULL_VALUES,
    STREAM_PREMATURE_CLOSE, STREAM_PUSH_AFTER_EOF, STREAM_UNSHIFT_AFTER_END_EVENT,
    STREAM_WRITE_AFTER_END, UNKNOWN_ENCODING,
};
use crate::modules::js::{Context, Outcome, call_method, get, is_nullish, put};
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::node_errors_shared_vm::{ErrorClass, build_coded};
use quench_runtime::{RootId, RootedError};
use ErrorClass::{Error, TypeError};

/// An error's class, Node code and message.
type Described = (ErrorClass, Code, String);

/// A stream error, by its Node code.
pub(crate) enum StreamError<'a> {
    /// `ERR_METHOD_NOT_IMPLEMENTED`, naming the method.
    MethodNotImplemented(&'a str),
    /// `ERR_STREAM_DESTROYED`, naming the operation.
    Destroyed(&'a str),
    /// `ERR_STREAM_ALREADY_FINISHED`, naming the operation.
    AlreadyFinished(&'a str),
    PushAfterEof,
    UnshiftAfterEndEvent,
    MultipleCallback,
    CannotPipe,
    NullValues,
    WriteAfterEnd,
    PrematureClose,
    /// `ERR_MISSING_ARGS`, naming the argument.
    MissingArgs(&'a str),
    /// `ERR_UNKNOWN_ENCODING`, with the encoding as given.
    UnknownEncoding(String),
    /// `ERR_INVALID_RETURN_VALUE`: what was expected, the function's name, what it returned.
    InvalidReturnValue(&'a str, String, RootId),
}

impl StreamError<'_> {
    /// The error's class, Node code and message. The payload errors format their message from
    /// their payload.
    fn describe(&self, c: &mut Context<'_>) -> Result<Described, RootedError> {
        match self.plain_message() {
            Some((class, code, message)) => Ok((class, code, message.to_owned())),
            None => self.describe_payload(c),
        }
    }

    /// The class, code and fixed message of an error that carries no payload.
    fn plain_message(&self) -> Option<(ErrorClass, Code, &'static str)> {
        Some(match self {
            Self::PushAfterEof => (Error, STREAM_PUSH_AFTER_EOF, "stream.push() after EOF"),
            Self::UnshiftAfterEndEvent => (
                Error,
                STREAM_UNSHIFT_AFTER_END_EVENT,
                "stream.unshift() after end event",
            ),
            Self::MultipleCallback => (Error, MULTIPLE_CALLBACK, "Callback called multiple times"),
            Self::CannotPipe => (Error, STREAM_CANNOT_PIPE, "Cannot pipe, not readable"),
            Self::NullValues => (
                TypeError,
                STREAM_NULL_VALUES,
                "May not write null values to stream",
            ),
            Self::WriteAfterEnd => (Error, STREAM_WRITE_AFTER_END, "write after end"),
            Self::PrematureClose => (Error, STREAM_PREMATURE_CLOSE, "Premature close"),
            Self::MethodNotImplemented(_)
            | Self::Destroyed(_)
            | Self::AlreadyFinished(_)
            | Self::MissingArgs(_)
            | Self::UnknownEncoding(_)
            | Self::InvalidReturnValue(..) => return None,
        })
    }

    /// The message of an error that formats its payload into it.
    fn describe_payload(&self, c: &mut Context<'_>) -> Result<Described, RootedError> {
        Ok(match self {
            Self::MethodNotImplemented(method) => (
                Error,
                METHOD_NOT_IMPLEMENTED,
                format!("The {method} method is not implemented"),
            ),
            Self::Destroyed(operation) => (
                Error,
                STREAM_DESTROYED,
                format!("Cannot call {operation} after a stream was destroyed"),
            ),
            Self::AlreadyFinished(operation) => (
                Error,
                STREAM_ALREADY_FINISHED,
                format!("Cannot call {operation} after a stream was finished"),
            ),
            Self::MissingArgs(name) => (
                TypeError,
                MISSING_ARGS,
                format!("The \"{name}\" argument must be specified"),
            ),
            Self::UnknownEncoding(encoding) => (
                TypeError,
                UNKNOWN_ENCODING,
                format!("Unknown encoding: {encoding}"),
            ),
            Self::InvalidReturnValue(expected, name, value) => (
                TypeError,
                INVALID_RETURN_VALUE,
                format!(
                    "Expected {expected} to be returned from the \"{name}\" function but got {}.",
                    returned_type(c, *value)?
                ),
            ),
            _ => unreachable!("plain stream errors are described by `plain_message`"),
        })
    }
}

/// `ERR_INVALID_RETURN_VALUE`'s description of what a function returned.
fn returned_type(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    if !is_nullish(c, value) {
        let constructor = get(c, value, "constructor")?;
        if !is_nullish(c, constructor) {
            let name = get(c, constructor, "name")?;
            if c.truthy_rooted(name)? {
                return Ok(format!("instance of {}", c.to_string(name)?));
            }
        }
    }
    Ok(format!("type {}", value_type_name(c, value)))
}

fn value_type_name(c: &mut Context<'_>, value: RootId) -> &'static str {
    match c.value_type_rooted(value) {
        Some(quench_runtime::ValueType::Undefined) | None => "undefined",
        Some(quench_runtime::ValueType::Null | quench_runtime::ValueType::Object) => "object",
        Some(quench_runtime::ValueType::Boolean) => "boolean",
        Some(quench_runtime::ValueType::Number) => "number",
        Some(quench_runtime::ValueType::String) => "string",
        Some(quench_runtime::ValueType::Symbol) => "symbol",
        Some(quench_runtime::ValueType::BigInt) => "bigint",
        Some(quench_runtime::ValueType::Function) => "function",
    }
}

/// The error, as Node's `new ERR_*()` makes it (not thrown).
pub(crate) fn create(c: &mut Context<'_>, error: StreamError<'_>) -> Outcome {
    let (class, code, message) = error.describe(c)?;
    build_coded(c, class, code, &message)
}

pub(crate) fn throw(c: &mut Context<'_>, error: StreamError<'_>) -> RootedError {
    match create(c, error) {
        Ok(value) => c.throw(value),
        Err(error) => error,
    }
}

/// An `ERR_INVALID_ARG_TYPE` error value: the thrown validation error, caught.
pub(crate) fn invalid_argument_type(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    expected: &str,
) -> Outcome {
    let thrown =
        super::super::util_shared_vm::argument_type_error_with_expected(c, value, name, expected)?;
    caught(thrown)
}

/// The value a thrown error carries.
pub(crate) fn caught(error: RootedError) -> Outcome {
    match error.exception {
        Some(value) => Ok(value),
        None => Err(error),
    }
}

/// The expected-type list for chunks Node accepts.
pub(crate) const CHUNK_TYPES: &str =
    "of type string or an instance of Buffer, TypedArray, or DataView";

/// `aggregateTwoErrors(inner, outer)`.
pub(crate) fn aggregate_two(c: &mut Context<'_>, inner: RootId, outer: RootId) -> Outcome {
    if c.truthy_rooted(inner)? && c.truthy_rooted(outer)? && !c.strict_equal_rooted(inner, outer)? {
        let errors = get(c, outer, "errors")?;
        if c.is_array_rooted(errors)? {
            call_method(c, errors, "push", &[inner])?;
            return Ok(outer);
        }
        let global = c.global_root()?;
        let aggregate = get(c, global, "AggregateError")?;
        let list = c.array_rooted(&[outer, inner])?;
        let message = get(c, outer, "message")?;
        let error = c.construct_rooted(aggregate, aggregate, &[list, message])?;
        let code = get(c, outer, "code")?;
        put(c, error, "code", code)?;
        return Ok(error);
    }
    Ok(if c.truthy_rooted(inner)? {
        inner
    } else {
        outer
    })
}

/// Whether `error` carries `code`.
pub(crate) fn has_code(
    c: &mut Context<'_>,
    error: RootId,
    code: &str,
) -> Result<bool, RootedError> {
    if is_nullish(c, error) {
        return Ok(false);
    }
    let value = get(c, error, "code")?;
    Ok(c.string_text(value)?.is_some_and(|text| text == code))
}
