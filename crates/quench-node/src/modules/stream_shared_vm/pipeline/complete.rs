//! A pipeline's completion: the first error it keeps, the stages it destroys, the release of
//! its signals, and the one callback it finally calls.

use crate::modules::node_errors_shared_vm::{abort_error, AbortLayout, Cause, ABORTED};
use quench_runtime::{RootId, RootedError};

use crate::modules::js::{arg, call_method, captures, get, is_nullish, put, Context, Outcome};
use crate::modules::stream_shared_vm::{
    errors, intrinsic, next_tick, number, put_bool, put_number, Slot,
};

/// `on_error`: a stage's error finishes the pipeline, unless it is an abort or a premature
/// close the pipeline reports itself.
pub(crate) fn on_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let error = arg(c, args, 0);
    if c.truthy_rooted(error)? {
        let name = get(c, error, "name")?;
        let aborted = c
            .string_text(name)?
            .is_some_and(|name| name == "AbortError");
        if !aborted
            && !errors::has_code(
                c,
                error,
                crate::modules::codes::STREAM_PREMATURE_CLOSE.as_str(),
            )?
        {
            finish_impl(c, record, error, false)?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn finish(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let error = arg(c, args, 0);
    let count = number(c, record, "finishCount")? - 1.0;
    put_number(c, record, "finishCount", count)?;
    finish_impl(c, record, error, count == 0.0)?;
    Ok(c.undefined())
}

pub(crate) fn finish_only_handle_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let error = arg(c, args, 0);
    finish_impl(c, record, error, false)?;
    Ok(c.undefined())
}

pub(crate) fn abort(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let signal = get(c, record, "outerSignal")?;
    let reason = if is_nullish(c, signal) {
        c.undefined()
    } else {
        get(c, signal, "reason")?
    };
    let error = abort_error(
        c,
        ABORTED,
        AbortLayout::CauseFirst,
        Some(Cause::Value(reason)),
        None,
    )?;
    finish_impl(c, record, error, false)?;
    Ok(c.undefined())
}

/// `finishImpl(err, final)`: keep the first error (a premature close yields to a real
/// one), destroy every stage on failure, and call back once the last stage finished.
pub(super) fn finish_impl(
    c: &mut Context<'_>,
    record: RootId,
    error: RootId,
    last: bool,
) -> Result<(), RootedError> {
    keep_error(c, record, error)?;
    let held = get(c, record, "error")?;
    if !c.truthy_rooted(held)? && !last {
        return Ok(());
    }
    destroy_stages(c, record)?;
    release_signals(c, record)?;
    if last {
        call_back(c, record)?;
    }
    Ok(())
}

/// Records `error` unless one is held already; a premature close yields to a real error.
fn keep_error(c: &mut Context<'_>, record: RootId, error: RootId) -> Result<(), RootedError> {
    let held = get(c, record, "error")?;
    if c.truthy_rooted(error)?
        && (!c.truthy_rooted(held)?
            || errors::has_code(
                c,
                held,
                crate::modules::codes::STREAM_PREMATURE_CLOSE.as_str(),
            )?)
    {
        put(c, record, "error", error)?;
    }
    Ok(())
}

/// Runs each stage's `destroy` with the pipeline's error, first registered first.
fn destroy_stages(c: &mut Context<'_>, record: RootId) -> Result<(), RootedError> {
    let destroys = get(c, record, "destroys")?;
    let undefined = c.undefined();
    while number(c, destroys, "length")? > 0.0 {
        let destroy = call_method(c, destroys, "shift", &[])?;
        let held = get(c, record, "error")?;
        c.call_rooted(destroy, undefined, &[held])?;
    }
    Ok(())
}

/// Disposes the outer signal's listener and aborts the pipeline's own controller.
fn release_signals(c: &mut Context<'_>, record: RootId) -> Result<(), RootedError> {
    let disposable = get(c, record, "disposable")?;
    if !is_nullish(c, disposable) {
        let key = intrinsic(c, |i| i.slot(Slot::Dispose))?;
        let dispose = c.get_property_rooted(disposable, key)?;
        c.call_rooted(dispose, disposable, &[])?;
    }
    let controller = get(c, record, "controller")?;
    if !is_nullish(c, controller) {
        call_method(c, controller, "abort", &[])?;
    }
    Ok(())
}

/// The last call: the last stage's cleanups when no error is held, then the callback, once.
fn call_back(c: &mut Context<'_>, record: RootId) -> Result<(), RootedError> {
    let held = get(c, record, "error")?;
    if !c.truthy_rooted(held)? {
        let cleanups = get(c, record, "lastStreamCleanup")?;
        let undefined = c.undefined();
        for cleanup in c.array_like_values_rooted(cleanups)? {
            c.call_rooted(cleanup, undefined, &[])?;
        }
    }
    let called = get(c, record, "called")?;
    if !c.truthy_rooted(called)? {
        put_bool(c, record, "called", true)?;
        let callback = get(c, record, "callback")?;
        let value = get(c, record, "value")?;
        next_tick(c, callback, &[held, value])?;
    }
    Ok(())
}

/// Counts `count` more finishes on the pipeline record.
pub(crate) fn add_finishes(
    c: &mut Context<'_>,
    record: RootId,
    count: f64,
) -> Result<(), RootedError> {
    let current = number(c, record, "finishCount")?;
    put_number(c, record, "finishCount", current + count)
}
