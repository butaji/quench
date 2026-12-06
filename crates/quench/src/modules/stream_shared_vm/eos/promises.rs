//! The promise form of `finished` (`stream/promises`) and the async disposal that settles one.

use super::*;
use crate::modules::js::{captures, is_null};

/// `finished(stream, opts)` from `stream/promises`.
pub(crate) fn promises_finished(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, mut options) = (arg(c, args, 0), arg(c, args, 1));
    if is_null(c, options) {
        options = c.object_rooted()?;
    }
    let mut auto_cleanup = false;
    if !is_nullish(c, options) {
        let cleanup = get(c, options, "cleanup")?;
        if c.truthy_rooted(cleanup)? {
            if c.rooted_value(cleanup)
                .and_then(|value| value.as_bool())
                .is_none()
            {
                return Err(super::super::super::util_shared_vm::argument_type_error(
                    c, cleanup, "cleanup", "boolean",
                )?);
            }
            auto_cleanup = true;
        }
    }
    let promise = c.pending_promise_rooted()?;
    let holder = c.null_object_rooted()?;
    let auto = c.boolean(auto_cleanup);
    let callback = closure(
        c,
        crate::host::shared_vm::operation!("streamPromisesFinishedSettle"),
        "",
        &[promise, holder, auto],
    )?;
    match super::super::attempt(eos(c, stream, options, callback))? {
        Ok(cleanup) => put(c, holder, "cleanup", cleanup)?,
        Err(thrown) => c.reject_promise_rooted(promise, thrown)?,
    }
    Ok(promise)
}

pub(crate) fn promises_finished_settle(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [promise, holder, auto] = captures(c)?;
    let error = arg(c, args, 0);
    if c.truthy_rooted(auto)? {
        let cleanup = get(c, holder, "cleanup")?;
        let undefined = c.undefined();
        c.call_rooted(cleanup, undefined, &[])?;
    }
    if c.truthy_rooted(error)? {
        c.reject_promise_rooted(promise, error)?;
    } else {
        let undefined = c.undefined();
        c.resolve_promise_rooted(promise, undefined)?;
    }
    Ok(c.undefined())
}

/// Which completion errors an async disposal tolerates.
#[derive(Clone, Copy)]
pub(crate) enum Tolerated {
    /// Only the error the disposal destroyed the stream with.
    Same,
    /// Any `AbortError`.
    Aborts,
}

/// The promise an async disposal returns: settled when the stream finishes.
pub(crate) fn settle_when_finished(
    c: &mut Context<'_>,
    stream: RootId,
    error: RootId,
    tolerated: Tolerated,
) -> Outcome {
    let promise = c.pending_promise_rooted()?;
    let aborts = c.boolean(matches!(tolerated, Tolerated::Aborts));
    let callback = closure(
        c,
        crate::host::shared_vm::operation!("streamDisposeSettle"),
        "",
        &[promise, error, aborts],
    )?;
    let undefined = c.undefined();
    match super::super::attempt(eos(c, stream, undefined, callback))? {
        Ok(_) => {}
        Err(thrown) => c.reject_promise_rooted(promise, thrown)?,
    }
    Ok(promise)
}

pub(crate) fn dispose_settle(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [promise, expected, aborts] = captures(c)?;
    let error = arg(c, args, 0);
    let tolerated = if !c.truthy_rooted(error)? {
        true
    } else if c.truthy_rooted(aborts)? {
        let name = get(c, error, "name")?;
        c.string_text(name)?
            .is_some_and(|name| name == "AbortError")
    } else {
        c.strict_equal_rooted(error, expected)?
    };
    if tolerated {
        let undefined = c.undefined();
        c.resolve_promise_rooted(promise, undefined)?;
    } else {
        c.reject_promise_rooted(promise, error)?;
    }
    Ok(c.undefined())
}
