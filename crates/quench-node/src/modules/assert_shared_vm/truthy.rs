//! The assertions over one value or none: `ok`, `fail` and `ifError`.
use super::error_object::assertion_error;
use super::{Assertion, Invocation, MESSAGE_ARG, OPERAND_COUNT, OPERATOR_ARG};
use crate::modules::console_format_shared_vm::{self as format, Options};
use crate::modules::js::{Context, arg, get, is_nullish, is_undefined, put};
use quench_runtime::{RootId, RootedError};

/// `innerOk`: a falsy value fails with the message, or with the falsy call's source.
pub(super) fn ok(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<(), RootedError> {
    let value = arg(c, args, 0);
    if c.truthy_rooted(value)? {
        return Ok(());
    }
    let (message, generated) = ok_message(c, args)?;
    let expected = c.boolean(true);
    let error = assertion_error(c, value, expected, "==", message, call)?;
    let generated = c.boolean(generated);
    put(c, error, "generatedMessage", generated)?;
    Err(c.throw(error))
}

/// The message a falsy `ok` reports, and whether it was generated: the default when there are
/// no arguments, the falsy call's source when no message is given, else the given message,
/// which an error is thrown as itself instead.
fn ok_message(c: &mut Context<'_>, args: &[RootId]) -> Result<(RootId, bool), RootedError> {
    if args.is_empty() {
        let message = c.string_rooted("No value argument passed to `assert.ok()`");
        return Ok((message, true));
    }
    let message = arg(c, args, 1);
    if !is_nullish(c, message) {
        if c.is_error_rooted(message)? {
            return Err(c.throw(message));
        }
        return Ok((message, false));
    }
    match c.caller_source_expression() {
        Some(source) => Ok((c.string_rooted(&assertion_source_message(&source)), true)),
        None => {
            let message = c.undefined();
            Err(
                crate::modules::util_shared_vm::argument_type_error_with_expected(
                    c,
                    message,
                    "message",
                    "one of type string or function",
                )?,
            )
        }
    }
}

/// `getErrMessage` escapes source control characters while retaining tabs and line breaks.
fn assertion_source_message(source: &str) -> String {
    use std::fmt::Write;
    let mut message = String::from("The expression evaluated to a falsy value:\n\n  ");
    for character in source.chars() {
        match character {
            '\u{08}' => message.push_str("\\b"),
            '\u{0c}' => message.push_str("\\f"),
            '\0'..='\u{1f}' if !matches!(character, '\t' | '\n') => {
                write!(message, "\\u{:04x}", character as u32).expect("writing to String");
            }
            _ => message.push(character),
        }
    }
    message.push('\n');
    message
}

/// `fail(message)`, and the legacy `fail(actual, expected, message, operator)`.
pub(super) fn fail(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<RootedError, RootedError> {
    let undefined = c.undefined();
    let first = arg(c, args, 0);
    let internal = is_nullish(c, first) && args.len() <= 1;
    let (actual, expected, message, operator) = if internal {
        (undefined, undefined, c.string_rooted("Failed"), undefined)
    } else if args.len() == 1 {
        (undefined, undefined, first, undefined)
    } else {
        let operator = if args.len() == OPERAND_COUNT {
            c.string_rooted("!=")
        } else {
            arg(c, args, OPERATOR_ARG)
        };
        (first, args[1], arg(c, args, MESSAGE_ARG), operator)
    };
    let operator = if is_undefined(c, operator) {
        Assertion::Fail.name().to_owned()
    } else {
        c.to_string(operator)?
    };
    if c.is_error_rooted(message)? {
        return Ok(c.throw(message));
    }
    let error = assertion_error(c, actual, expected, &operator, message, call)?;
    if internal {
        let generated = c.boolean(true);
        put(c, error, "generatedMessage", generated)?;
    }
    Ok(c.throw(error))
}

/// `ifError(value)`: anything but null and undefined fails.
pub(super) fn if_error(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<(), RootedError> {
    let value = arg(c, args, 0);
    if is_nullish(c, value) {
        return Ok(());
    }
    let mut text = "ifError got unwanted exception: ".to_owned();
    let message = if c.is_object_rooted(value)? {
        get(c, value, "message")?
    } else {
        c.undefined()
    };
    match c.string_text(message)? {
        Some(message) if message.is_empty() => {
            let constructor = get(c, value, "constructor")?;
            if c.truthy_rooted(constructor)? {
                let name = get(c, constructor, "name")?;
                text += &c.to_string(name)?;
            }
        }
        Some(message) => text += &message,
        None => text += &format::inspect(c, value, Options::default())?,
    }
    let message = c.string_rooted(&text);
    let null = c.null();
    let error = assertion_error(c, value, null, "ifError", message, call)?;
    Err(c.throw(error))
}
