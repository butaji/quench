//! The comparison assertions: `equal`, `strictEqual` and `deepEqual` with their negations, and
//! `match`/`doesNotMatch`, with the `RegExp` test they share with `throws`.
use super::error_object::{assertion_error, fail_with};
use super::{type_of, Assertion, Invocation, MESSAGE_ARG, OPERAND_COUNT};
use crate::modules::console_format_shared_vm::{self as format, Options};
use crate::modules::js::{arg, get, put, Context};
use crate::modules::node_errors_shared_vm::ensure_built;
use crate::modules::util_comparisons_shared_vm::{self as comparisons, Mode};
use quench_runtime::{RootId, RootedError, ValueType};

/// The `actual` and `expected` every comparison takes; a missing one is a `missing_args` error.
fn comparison_operands(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(RootId, RootId), RootedError> {
    if args.len() < OPERAND_COUNT {
        return Err(crate::modules::event_target_shared_vm::missing_args(
            c,
            &["actual", "expected"],
        ));
    }
    Ok((arg(c, args, 0), arg(c, args, 1)))
}

/// A number `NaN`.
fn is_not_a_number(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .and_then(|value| value.as_number())
        .is_some_and(f64::is_nan)
}

/// `equal`/`notEqual`: `==`, with `NaN` equal to itself.
pub(super) fn loose_equality(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<(), RootedError> {
    let (actual, expected) = comparison_operands(c, args)?;
    let message = arg(c, args, MESSAGE_ARG);
    let equal = c.equal_rooted(actual, expected)?
        || (is_not_a_number(c, actual) && is_not_a_number(c, expected));
    let expect_equal = call.assertion == Assertion::Equal;
    if equal == expect_equal {
        return Ok(());
    }
    let operator = if expect_equal { "==" } else { "!=" };
    Err(fail_with(c, actual, expected, operator, message, call)?)
}

/// `strictEqual`/`notStrictEqual`: `Object.is`.
pub(super) fn strict_equality(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<(), RootedError> {
    let (actual, expected) = comparison_operands(c, args)?;
    let message = arg(c, args, MESSAGE_ARG);
    if c.same_value_rooted(actual, expected)? != (call.assertion == Assertion::StrictEqual) {
        return Err(fail_with(
            c,
            actual,
            expected,
            call.assertion.name(),
            message,
            call,
        )?);
    }
    Ok(())
}

/// `deepEqual`, `deepStrictEqual`, `partialDeepStrictEqual` and their negations.
pub(super) fn deep_equality(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<(), RootedError> {
    let (actual, expected) = comparison_operands(c, args)?;
    let message = arg(c, args, MESSAGE_ARG);
    let mode = deep_comparison_mode(&call.assertion);
    let expect_equal = matches!(
        call.assertion,
        Assertion::DeepEqual | Assertion::DeepStrictEqual | Assertion::PartialDeepStrictEqual
    );
    if comparisons::deep_equal(c, actual, expected, mode)? != expect_equal {
        return Err(fail_with(
            c,
            actual,
            expected,
            call.assertion.name(),
            message,
            call,
        )?);
    }
    Ok(())
}

/// The comparison strictness a deep assertion applies to its operands.
fn deep_comparison_mode(assertion: &Assertion) -> Mode {
    match assertion {
        Assertion::DeepStrictEqual | Assertion::NotDeepStrictEqual => Mode::Strict,
        Assertion::PartialDeepStrictEqual => Mode::Partial,
        Assertion::Ok
        | Assertion::Fail
        | Assertion::Equal
        | Assertion::NotEqual
        | Assertion::DeepEqual
        | Assertion::NotDeepEqual
        | Assertion::StrictEqual
        | Assertion::NotStrictEqual
        | Assertion::Match
        | Assertion::DoesNotMatch
        | Assertion::Throws
        | Assertion::Rejects
        | Assertion::DoesNotThrow
        | Assertion::DoesNotReject
        | Assertion::IfError
        | Assertion::Strict => Mode::Loose,
    }
}

/// `match`/`doesNotMatch(string, regexp, message)`.
pub(super) fn matches(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<(), RootedError> {
    let (string, regexp, message) = (arg(c, args, 0), arg(c, args, 1), arg(c, args, MESSAGE_ARG));
    let assertion = call.assertion;
    ensure_built(
        c.has_builtin_brand_rooted(regexp, quench_runtime::BuiltinBrand::RegExp)?,
        || crate::modules::util_shared_vm::argument_type_error(c, regexp, "regexp", "RegExp"),
    )?;
    let expect_match = assertion == Assertion::Match;
    let is_string = c.value_type_rooted(string) == Some(ValueType::String);
    if is_string && regexp_matches(c, regexp, string)? == expect_match {
        return Ok(());
    }
    if c.is_error_rooted(message)? {
        return Err(c.throw(message));
    }
    let generated = !c.truthy_rooted(message)?;
    let message = if generated {
        let text = match_message(c, string, regexp, expect_match, is_string)?;
        c.string_rooted(&text)
    } else {
        message
    };
    let error = assertion_error(c, string, regexp, assertion.name(), message, call)?;
    let generated = c.boolean(generated);
    put(c, error, "generatedMessage", generated)?;
    Err(c.throw(error))
}

/// The generated message of a failed `match`: the string's type when it is not a string, else
/// the regular expression and the input.
fn match_message(
    c: &mut Context<'_>,
    string: RootId,
    regexp: RootId,
    expect_match: bool,
    is_string: bool,
) -> Result<String, RootedError> {
    if !is_string {
        let kind = type_of(c, string);
        let inspected = format::inspect(c, string, Options::default())?;
        return Ok(format!(
            "The \"string\" argument must be of type string. Received type {kind} ({inspected})"
        ));
    }
    let lead = if expect_match {
        "The input did not match the regular expression "
    } else {
        "The input was expected to not match the regular expression "
    };
    let pattern = format::inspect(c, regexp, Options::default())?;
    let input = format::inspect(c, string, Options::default())?;
    Ok(format!("{lead}{pattern}. Input:\n\n{input}\n"))
}

/// `RegExpPrototypeExec(regexp, string) !== null`.
pub(super) fn regexp_matches(
    c: &mut Context<'_>,
    regexp: RootId,
    string: RootId,
) -> Result<bool, RootedError> {
    let global = c.global_root()?;
    let constructor = get(c, global, "RegExp")?;
    let prototype = get(c, constructor, "prototype")?;
    let exec = get(c, prototype, "exec")?;
    let result = c.call_rooted(exec, regexp, &[string])?;
    Ok(!c.rooted_value(result).is_some_and(|value| value.is_null()))
}
