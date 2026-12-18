//! `AssertionError`: its class, its constructor, and the error object every failed assertion
//! throws.
use super::exports::function_of;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::message::generated_message;
use super::{Invocation, DEFAULT_DIFF};
use crate::modules::js::{arg, get, is_nullish, is_undefined, memo, put, Context};
use quench_runtime::{RootId, RootedError};
use crate::host::shared_vm::operation;
use crate::modules::node_errors_shared_vm::ensure_built;

const ERROR_CLASS_KEY: &str = "\0builtin:assert/AssertionError";
const ERROR_CODE: &str = crate::modules::codes::ASSERTION.as_str();
const ERROR_NAME: &str = "AssertionError";
/// The `AssertionError` constructor's option fields, in the order they are read.
const FAILURE_FIELDS: [&str; 6] = [
    "message",
    "actual",
    "expected",
    "operator",
    "stackStartFn",
    "diff",
];

/// What an `AssertionError` reports.
struct Failure {
    actual: RootId,
    expected: RootId,
    operator: RootId,
    operator_text: String,
    message: RootId,
    start: RootId,
    diff: RootId,
}

/// The `AssertionError` class, built once: a constructor over `Error` whose instances are
/// genuine errors.
pub(super) fn error_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    memo(c, ERROR_CLASS_KEY, build_error_class)
}

fn build_error_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let class = c.host_constructor_named(
        operation!("assertAssertionError"),
        ERROR_NAME,
    )?;
    let global = c.global_root()?;
    let error = get(c, global, "Error")?;
    c.set_prototype_rooted(class, error)?;
    let prototype = get(c, class, "prototype")?;
    let error_prototype = get(c, error, "prototype")?;
    c.set_prototype_rooted(prototype, error_prototype)?;
    let to_string = c.host_function_named(
        operation!("assertErrorToString"),
        "toString",
    )?;
    let to_string_member = Member::Data(Key::Name("toString"), DataValue::Capture(0));
    install_members(c, prototype, &[to_string_member], Attrs::HIDDEN, &[to_string])?;
    let prototype_member = Member::Data(Key::Name("prototype"), DataValue::Capture(0));
    install_members(c, class, &[prototype_member], Attrs::of(&[]), &[prototype])?;
    Ok(class)
}

/// `AssertionError.prototype.toString`: `${name} [${code}]: ${message}`.
pub(crate) fn error_to_string(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let mut parts = Vec::new();
    for name in ["name", "code", "message"] {
        let value = get(c, receiver, name)?;
        parts.push(c.to_string(value)?);
    }
    Ok(c.string_rooted(&format!("{} [{}]: {}", parts[0], parts[1], parts[2])))
}

/// `new AssertionError({ message, actual, expected, operator, stackStartFn, diff })`.
pub(crate) fn error_constructor(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = arg(c, args, 0);
    ensure_built(c.is_object_rooted(options)?, || crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        ))?;
    let fields = FAILURE_FIELDS.map(|name| get(c, options, name));
    let [message, actual, expected, operator, start, diff] = fields;
    let operator = operator?;
    let operator_text = if is_undefined(c, operator) {
        String::new()
    } else {
        c.to_string(operator)?
    };
    let class = error_class(c)?;
    let target = c.new_target_rooted().unwrap_or(class);
    let failure = Failure {
        actual: actual?,
        expected: expected?,
        operator,
        operator_text,
        message: message?,
        start: start?,
        diff: diff?,
    };
    build_error(c, &failure, target)
}

/// `build_error`: an error of `target`'s prototype carrying the failure's fields and stack.
fn build_error(
    c: &mut Context<'_>,
    failure: &Failure,
    target: RootId,
) -> Result<RootId, RootedError> {
    let generated = is_nullish(c, failure.message);
    let text = failure_text(c, failure, generated)?;
    let error = c.error_rooted(&text)?;
    let prototype = get(c, target, "prototype")?;
    c.set_prototype_rooted(error, prototype)?;
    let generated = c.boolean(generated);
    put(c, error, "generatedMessage", generated)?;
    let code = c.string_rooted(ERROR_CODE);
    put(c, error, "code", code)?;
    put(c, error, "actual", failure.actual)?;
    put(c, error, "expected", failure.expected)?;
    put(c, error, "operator", failure.operator)?;
    let diff = if is_undefined(c, failure.diff) {
        c.string_rooted(DEFAULT_DIFF)
    } else {
        failure.diff
    };
    put(c, error, "diff", diff)?;
    capture_stack(c, error, failure.start)?;
    Ok(error)
}

/// The message of a failure: generated from its values when it has none, else its own, with
/// the strict operators' diff over the message.
fn failure_text(
    c: &mut Context<'_>,
    failure: &Failure,
    generated: bool,
) -> Result<String, RootedError> {
    if generated {
        let (actual, expected) = stackless_pair(c, failure.actual, failure.expected)?;
        return generated_message(c, actual, expected, &failure.operator_text, None);
    }
    if matches!(
        failure.operator_text.as_str(),
        "deepStrictEqual" | "strictEqual" | "partialDeepStrictEqual"
    ) {
        let custom = c.to_string(failure.message)?;
        return generated_message(
            c,
            failure.actual,
            failure.expected,
            &failure.operator_text,
            Some(custom),
        );
    }
    c.to_string(failure.message)
}

/// Two errors with stacks are described by their stackless copies.
fn stackless_pair(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
) -> Result<(RootId, RootId), RootedError> {
    if is_error_with_stack(c, actual)? && is_error_with_stack(c, expected)? {
        Ok((copy_error(c, actual)?, copy_error(c, expected)?))
    } else {
        Ok((actual, expected))
    }
}

/// `captureStackTrace` from `start`, with the stack's header naming the code as Node's does,
/// then the error's name is the class's.
fn capture_stack(c: &mut Context<'_>, error: RootId, start: RootId) -> Result<(), RootedError> {
    let coded = c.string_rooted(&format!("{ERROR_NAME} [{ERROR_CODE}]"));
    let coded_member = Member::Data(Key::Name("name"), DataValue::Capture(0));
    install_members(c, error, &[coded_member], Attrs::HIDDEN, &[coded])?;
    let global = c.global_root()?;
    let error_constructor = get(c, global, "Error")?;
    let capture = get(c, error_constructor, "captureStackTrace")?;
    if c.is_callable_rooted(start)? {
        c.call_rooted(capture, error_constructor, &[error, start])?;
    } else {
        c.call_rooted(capture, error_constructor, &[error])?;
    }
    get(c, error, "stack")?;
    let name = c.string_rooted(ERROR_NAME);
    let name_member = Member::Data(Key::Name("name"), DataValue::Capture(0));
    install_members(c, error, &[name_member], Attrs::HIDDEN, &[name])?;
    Ok(())
}

/// An `Error` instance with a `stack`, whose message shows a stackless copy.
fn is_error_with_stack(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(false);
    }
    let stack = c.string_rooted("stack");
    if !c.has_property_rooted(value, stack)? {
        return Ok(false);
    }
    let global = c.global_root()?;
    let error = get(c, global, "Error")?;
    c.instance_of_rooted(value, error)
}

/// `copyError`: the error's prototype and own enumerable properties, its message and
/// (copied) cause as hidden own properties, and no stack.
fn copy_error(c: &mut Context<'_>, source: RootId) -> Result<RootId, RootedError> {
    let target = c.object_rooted()?;
    let prototype = c.prototype_rooted(source)?;
    c.set_prototype_rooted(target, prototype)?;
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    let assign = get(c, object, "assign")?;
    c.call_rooted(assign, object, &[target, source])?;
    let message = get(c, source, "message")?;
    let message_member = Member::Data(Key::Name("message"), DataValue::Capture(0));
    install_members(c, target, &[message_member], Attrs::of(&[]), &[message])?;
    if c.has_own_property_rooted(source, quench_runtime::static_name!("cause"))? {
        let cause = get(c, source, "cause")?;
        let cause = if crate::modules::util_inspect_shared_vm::is_error(c, cause)? {
            copy_error(c, cause)?
        } else {
            cause
        };
        let cause_member = Member::Data(Key::Name("cause"), DataValue::Capture(0));
        install_members(c, target, &[cause_member], Attrs::of(&[]), &[cause])?;
    }
    Ok(target)
}

/// `innerFail`: an Error message is thrown itself, anything else as an AssertionError's.
pub(super) fn fail_with(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    operator: &str,
    message: RootId,
    call: Invocation,
) -> Result<RootedError, RootedError> {
    if c.is_error_rooted(message)? {
        return Ok(c.throw(message));
    }
    let error = assertion_error(c, actual, expected, operator, message, call)?;
    Ok(c.throw(error))
}

/// The `AssertionError` of a failed `operator` assertion of `call`.
pub(super) fn assertion_error(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    operator: &str,
    message: RootId,
    call: Invocation,
) -> Result<RootId, RootedError> {
    let class = error_class(c)?;
    let operator_value = c.string_rooted(operator);
    let start = function_of(c, call.assertion)?;
    let failure = Failure {
        actual,
        expected,
        operator: operator_value,
        operator_text: operator.to_owned(),
        message,
        start,
        diff: call.diff,
    };
    build_error(c, &failure, class)
}
