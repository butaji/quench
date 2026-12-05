//! The throws family: `throws` and `doesNotThrow` call their function, then check the thrown
//! value against the expected error, as `rejects` and `doesNotReject` do once a promise settles.
use super::error_object::fail_with;
use super::expected::{expected_exception, has_matching_error};
use super::{Assertion, Invocation, is_object_like};
use crate::modules::js::{Context, arg, get, is_nullish};
use quench_runtime::{RootId, RootedError, ValueType};

/// The arguments after the function of a throws-family call that hold an `error` and a message.
const ERROR_AND_MESSAGE_ARGS: usize = 2;

/// `throws`/`doesNotThrow(fn, error, message)`: the call's thrown value, checked by the family.
pub(super) fn throws_family(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<(), RootedError> {
    let function = arg(c, args, 0);
    if !c.is_callable_rooted(function)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, function, "fn", "function",
        )?);
    }
    let undefined = c.undefined();
    let thrown = match c.call_rooted(function, undefined, &[]) {
        Ok(_) => None,
        Err(error) => Some(error.exception.ok_or(error)?),
    };
    let rest = args.get(1..).unwrap_or_default();
    if call.assertion == Assertion::Throws {
        expects_error(c, call, thrown, rest)
    } else {
        expects_no_error(c, call, thrown, rest)
    }
}

/// `(error, message)` of a throws-family call, a string `error` being the message.
fn error_and_message(
    c: &mut Context<'_>,
    call: Invocation,
    thrown: Option<RootId>,
    rest: &[RootId],
) -> Result<(RootId, RootId), RootedError> {
    let error = arg(c, rest, 0);
    let message = arg(c, rest, 1);
    if c.value_type_rooted(error) != Some(ValueType::String) {
        if !is_nullish(c, error) && !is_object_like(c, error) {
            return Err(invalid_error_argument(c, error)?);
        }
        return Ok((error, message));
    }
    if matches!(call.assertion, Assertion::Throws | Assertion::Rejects) {
        if rest.len() == ERROR_AND_MESSAGE_ARGS {
            return Err(invalid_error_argument(c, error)?);
        }
        if let Some(actual) = thrown {
            if let Some(detail) = identical_detail(c, actual, error)? {
                return Err(ambiguous_argument(c, &detail)?);
            }
        }
    }
    let undefined = c.undefined();
    Ok((undefined, error))
}

/// What a thrown value says when it is identical to the message: its own message when it is an
/// object, else itself.
fn identical_detail(
    c: &mut Context<'_>,
    actual: RootId,
    message: RootId,
) -> Result<Option<String>, RootedError> {
    if c.is_object_rooted(actual)? {
        let actual_message = get(c, actual, "message")?;
        Ok(c.strict_equal_rooted(actual_message, message)?.then(|| {
            format!(
                "The error message \"{}\" is identical to the message.",
                c.to_string(actual_message).unwrap_or_default()
            )
        }))
    } else {
        Ok(c.strict_equal_rooted(actual, message)?.then(|| {
            format!(
                "The error \"{}\" is identical to the message.",
                c.to_string(actual).unwrap_or_default()
            )
        }))
    }
}

/// The `TypeError` of an `error/message` argument that repeats the thrown value's message.
fn ambiguous_argument(c: &mut Context<'_>, detail: &str) -> Result<RootedError, RootedError> {
    let failure = c.type_error_rooted(&format!(
        "The \"error/message\" argument is ambiguous. {detail}"
    ))?;
    crate::modules::node_errors_shared_vm::decorate_type_error(
        c,
        failure,
        crate::modules::codes::AMBIGUOUS_ARGUMENT,
    )?;
    Ok(c.throw(failure))
}

fn invalid_error_argument(c: &mut Context<'_>, error: RootId) -> Result<RootedError, RootedError> {
    crate::modules::util_shared_vm::argument_type_error_with_expected(
        c,
        error,
        "error",
        "of type function or an instance of Error, RegExp, or Object",
    )
}

/// `expectsError`'s failure when nothing was thrown: `Missing expected exception` (or
/// `rejection`), with the expected error's name and message.
fn missing_exception(
    c: &mut Context<'_>,
    call: Invocation,
    error: RootId,
    message: RootId,
) -> Result<RootedError, RootedError> {
    let mut details = String::new();
    if is_object_like(c, error) {
        let name = get(c, error, "name")?;
        if c.truthy_rooted(name)? {
            details += &format!(" ({})", c.to_string(name)?);
        }
    }
    details += &if c.truthy_rooted(message)? {
        format!(": {}", c.to_string(message)?)
    } else {
        ".".to_owned()
    };
    let kind = if call.assertion == Assertion::Rejects {
        "rejection"
    } else {
        "exception"
    };
    let undefined = c.undefined();
    let text = c.string_rooted(&format!("Missing expected {kind}{details}"));
    fail_with(c, undefined, error, call.assertion.name(), text, call)
}

/// `expectsError`: no throw fails with "Missing expected exception", a thrown value is
/// checked against `error`.
pub(super) fn expects_error(
    c: &mut Context<'_>,
    call: Invocation,
    thrown: Option<RootId>,
    rest: &[RootId],
) -> Result<(), RootedError> {
    let (error, message) = error_and_message(c, call, thrown, rest)?;
    let Some(actual) = thrown else {
        return Err(missing_exception(c, call, error, message)?);
    };
    if !c.truthy_rooted(error)? {
        return Ok(());
    }
    expected_exception(c, call, actual, error, message)
}

/// `expectsNoError`: a thrown value fails as unwanted when it matches `error`, else is
/// rethrown.
pub(super) fn expects_no_error(
    c: &mut Context<'_>,
    call: Invocation,
    thrown: Option<RootId>,
    rest: &[RootId],
) -> Result<(), RootedError> {
    let assertion = call.assertion;
    let Some(actual) = thrown else { return Ok(()) };
    let (error, message) = error_and_message(c, call, None, rest)?;
    if !c.truthy_rooted(error)? || has_matching_error(c, actual, error)? {
        let details = if c.truthy_rooted(message)? {
            format!(": {}", c.to_string(message)?)
        } else {
            ".".to_owned()
        };
        let kind = if assertion == Assertion::DoesNotReject {
            "rejection"
        } else {
            "exception"
        };
        let actual_message = if is_object_like(c, actual) {
            get(c, actual, "message")?
        } else {
            c.undefined()
        };
        let actual_message = c.to_string(actual_message)?;
        let text = c.string_rooted(&format!(
            "Got unwanted {kind}{details}\nActual message: \"{actual_message}\""
        ));
        return Err(fail_with(c, actual, error, assertion.name(), text, call)?);
    }
    Err(c.throw(actual))
}
