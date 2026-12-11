//! The promise assertions: `rejects` and `doesNotReject` wait for `promiseFn`'s promise, then
//! check its settlement as the throws family checks a throw.
use super::throws::{expects_error, expects_no_error};
use super::{Assertion, Invocation};
use crate::modules::js::{Context, arg, get};
use quench_runtime::{RootId, RootedError};

/// `checkIsPromise`: a promise, or an object with `then` and `catch` methods.
fn is_promise_like(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if c.is_promise_rooted(value)? {
        return Ok(true);
    }
    if !c.is_object_rooted(value)? {
        return Ok(false);
    }
    for method in ["then", "catch"] {
        let function = get(c, value, method)?;
        if !c.is_callable_rooted(function)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The promise a `promiseFn` call returns. A call's error, or a returned value that is not
/// promise-like, is the rejection the assertion reports; a failure to inspect the call aborts
/// the assertion.
fn returned_promise(
    c: &mut Context<'_>,
    source: RootId,
) -> Result<Result<RootId, RootedError>, RootedError> {
    let undefined = c.undefined();
    let result = match c.call_rooted(source, undefined, &[]) {
        Ok(result) => result,
        Err(error) => return Ok(Err(error)),
    };
    if is_promise_like(c, result)? {
        return Ok(Ok(result));
    }
    let received = crate::modules::util_shared_vm::argument_type_description(c, result)?;
    let error = c.type_error_rooted(&format!("Expected instance of Promise to be returned from the \"promiseFn\" function but got {received}."))?;
    crate::modules::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::INVALID_RETURN_VALUE,
    )?;
    Ok(Err(c.throw(error)))
}

/// The promise `source` stands for: a promise itself, or the promise a function returns. The
/// inner error is the rejection the assertion reports; the outer one aborts the assertion.
fn awaited_target(
    c: &mut Context<'_>,
    source: RootId,
) -> Result<Result<RootId, RootedError>, RootedError> {
    if c.is_callable_rooted(source)? {
        return returned_promise(c, source);
    }
    if is_promise_like(c, source)? {
        return Ok(Ok(source));
    }
    let error = match crate::modules::util_shared_vm::argument_type_error_with_expected(
        c,
        source,
        "promiseFn",
        "of type function or an instance of Promise",
    ) {
        Ok(error) | Err(error) => error,
    };
    Ok(Err(error))
}

/// `rejects`/`doesNotReject(promiseFn, error, message)`: the promise settles, then the
/// rejection is checked as `throws`/`doesNotThrow` check a throw.
pub(super) fn awaiting(
    c: &mut Context<'_>,
    call: Invocation,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let promise = c.pending_promise_rooted()?;
    let source = arg(c, args, 0);
    let target = match awaited_target(c, source)? {
        Ok(target) => target,
        Err(error) => {
            let Some(reason) = error.exception else {
                return Err(error);
            };
            c.reject_promise_rooted(promise, reason)?;
            return Ok(promise);
        }
    };
    let rest = c.array_rooted(args.get(1..).unwrap_or_default())?;
    let code = c.number(call.assertion.code());
    let state = c.array_rooted(&[promise, rest, code, call.diff])?;
    let fulfilled =
        c.host_function_with_data(crate::host::shared_vm::operation!("assertSettled"), state)?;
    let rejected =
        c.host_function_with_data(crate::host::shared_vm::operation!("assertRejected"), state)?;
    let then = get(c, target, "then")?;
    c.call_rooted(then, target, &[fulfilled, rejected])?;
    Ok(promise)
}

/// The settlement of an awaited promise: `thrown` is its rejection reason, `None` when it
/// fulfilled. The assertion's state is `[promise, rest, code, diff]`.
fn settle(c: &mut Context<'_>, thrown: Option<RootId>) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let parts = c.array_like_values_rooted(state)?;
    let [promise, rest, code, diff] = parts[..] else {
        return Err(RootedError::host("assertion settlement malformed"));
    };
    let assertion = Assertion::ALL[c.to_number(code)? as usize];
    let call = Invocation { assertion, diff };
    let rest = c.array_like_values_rooted(rest)?;
    let checked = if assertion == Assertion::Rejects {
        expects_error(c, call, thrown, &rest)
    } else {
        expects_no_error(c, call, thrown, &rest)
    };
    match checked {
        Ok(()) => {
            let undefined = c.undefined();
            c.resolve_promise_rooted(promise, undefined)?;
        }
        Err(error) => {
            let Some(reason) = error.exception else {
                return Err(error);
            };
            c.reject_promise_rooted(promise, reason)?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn settled(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    settle(c, None)
}

pub(crate) fn rejected(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let reason = arg(c, args, 0);
    settle(c, Some(reason))
}
