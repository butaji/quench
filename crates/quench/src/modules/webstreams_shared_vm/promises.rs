//! Promises and the internal algorithm slots of the streams controllers.

use super::*;

/// A new pending promise.
pub(crate) fn deferred(c: &mut Context<'_>) -> Outcome {
    c.pending_promise_rooted()
}

/// `PromiseResolve(%Promise%, value)`.
pub(crate) fn resolved(c: &mut Context<'_>, value: RootId) -> Outcome {
    if c.is_promise_rooted(value)? {
        let constructor = get(c, value, "constructor")?;
        let global = c.global_root()?;
        let promise = get(c, global, "Promise")?;
        if same(c, constructor, promise)? {
            return Ok(value);
        }
    }
    let promise = deferred(c)?;
    c.resolve_promise_rooted(promise, value)?;
    Ok(promise)
}

pub(crate) fn resolved_undefined(c: &mut Context<'_>) -> Outcome {
    let promise = deferred(c)?;
    let undefined = c.undefined();
    c.resolve_promise_rooted(promise, undefined)?;
    Ok(promise)
}

/// `PromiseReject(reason)`.
pub(crate) fn rejected(c: &mut Context<'_>, reason: RootId) -> Outcome {
    let promise = deferred(c)?;
    c.reject_promise_rooted(promise, reason)?;
    Ok(promise)
}

/// A promise rejected with `error`, as a method reports a failed precondition.
pub(crate) fn rejected_with(c: &mut Context<'_>, error: WebError<'_>) -> Outcome {
    let error = create_error(c, error)?;
    rejected(c, error)
}

pub(crate) fn is_pending(c: &mut Context<'_>, promise: RootId) -> Result<bool, RootedError> {
    Ok(matches!(
        c.promise_snapshot_rooted(promise)?,
        Some(PromiseSnapshot::Pending)
    ))
}

/// Resolves `promise` if it is still pending (a deferred's `resolve?.()`).
pub(crate) fn settle(c: &mut Context<'_>, promise: RootId, value: RootId) -> Done {
    if is_pending(c, promise)? {
        c.resolve_promise_rooted(promise, value)?;
    }
    Ok(())
}

pub(crate) fn settle_undefined(c: &mut Context<'_>, promise: RootId) -> Done {
    let undefined = c.undefined();
    settle(c, promise, undefined)
}

/// Rejects `promise` if it is still pending (a deferred's `reject?.()`).
pub(crate) fn fail(c: &mut Context<'_>, promise: RootId, reason: RootId) -> Done {
    if is_pending(c, promise)? {
        c.reject_promise_rooted(promise, reason)?;
    }
    Ok(())
}

pub(crate) fn mark_handled(c: &mut Context<'_>, promise: RootId) -> Done {
    c.mark_promise_handled_rooted(promise)
}

/// `PromisePrototypeThen(promise, fulfilled, rejected)` with the original `then`.
pub(crate) fn then(
    c: &mut Context<'_>,
    promise: RootId,
    fulfilled: RootId,
    rejected: RootId,
) -> Outcome {
    let then = intrinsic(c, key::THEN)?;
    c.call_rooted(then, promise, &[fulfilled, rejected])
}

/// `then` with reactions of the family `M`, each closing over `captures`.
pub(crate) fn upon<M: Members>(
    c: &mut Context<'_>,
    promise: RootId,
    fulfilled: Option<M>,
    rejected: Option<M>,
    captures: &[RootId],
) -> Outcome {
    let fulfilled = reaction(c, fulfilled, captures)?;
    let rejected = reaction(c, rejected, captures)?;
    then(c, promise, fulfilled, rejected)
}

fn reaction<M: Members>(c: &mut Context<'_>, member: Option<M>, captures: &[RootId]) -> Outcome {
    match member {
        Some(member) => host_members::function(c, member, "", captures),
        None => Ok(c.undefined()),
    }
}

/// Webidl's "invoke a callback function" for promise-returning callbacks: Node's
/// `async function invokePromiseCallback(fn, thisArg, ...args)`.
pub(crate) fn promise_call(
    c: &mut Context<'_>,
    function: RootId,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let promise = deferred(c)?;
    match c.call_rooted(function, this, args) {
        Ok(value) => c.resolve_promise_rooted(promise, value)?,
        Err(RootedError {
            exception: Some(error),
            ..
        }) => c.reject_promise_rooted(promise, error)?,
        Err(error) => return Err(error),
    }
    Ok(promise)
}

/// An internal algorithm slot: the user callback `function` with `this`, called as
/// `promise_call` does, or an internal one (`this` absent) that returns its promise.
/// An absent callback is Node's `nonOp*`, an already fulfilled promise.
pub(crate) fn run_algorithm(
    c: &mut Context<'_>,
    controller: RootId,
    name: &str,
    args: &[RootId],
) -> Outcome {
    let function = get(c, controller, name)?;
    if !c.is_callable_rooted(function)? {
        return resolved_undefined(c);
    }
    let user = get(c, controller, algorithm::SOURCE)?;
    if flag(c, controller, algorithm::INTERNAL)? {
        let undefined = c.undefined();
        return c.call_rooted(function, undefined, args);
    }
    promise_call(c, function, user, args)
}

/// The controller fields that say how its algorithms are called.
pub(crate) mod algorithm {
    pub(crate) use crate::modules::keys::SOURCE;
    /// Whether the algorithms are the module's own (they return promises directly).
    pub(crate) const INTERNAL: &str = "internal";
}
