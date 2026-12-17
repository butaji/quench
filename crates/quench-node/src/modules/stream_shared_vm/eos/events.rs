//! The node-stream listeners `eos` installs: each records how the stream ended on the shared
//! record, then settles the callback once the stream's halves have finished.

use super::super::errors::StreamError;
use super::super::remove_listener;
use super::*;
use crate::modules::js::captures;
use crate::modules::node_errors_shared_vm::{abort_error, AbortLayout, Cause, ABORTED};

/// `readableFinished`/`writableFinished` set, `willEmitClose` dropped for a destroyed
/// stream; whether the callback still waits for the close event.
fn finished_half(
    c: &mut Context<'_>,
    record: RootId,
    own: &str,
    other: &str,
    other_finished: &str,
) -> Result<(), RootedError> {
    put_bool(c, record, own, true)?;
    let stream = get(c, record, "stream")?;
    let destroyed = get(c, stream, "destroyed")?;
    if c.truthy_rooted(destroyed)? {
        put_bool(c, record, "willEmitClose", false)?;
    }
    let live = get(c, stream, other)?;
    if super::super::truthy_member(c, record, "willEmitClose")?
        && (!c.truthy_rooted(live)? || super::super::truthy_member(c, record, other)?)
    {
        return Ok(());
    }
    if !super::super::truthy_member(c, record, other)?
        || super::super::truthy_member(c, record, other_finished)?
    {
        invoke(c, record, &[], false)?;
    }
    Ok(())
}

pub(crate) fn on_legacy_finish(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let stream = get(c, record, "stream")?;
    let writable = get(c, stream, "writable")?;
    if !c.truthy_rooted(writable)? {
        finished_half(
            c,
            record,
            "writableFinished",
            "readable",
            "readableFinished",
        )?;
    }
    Ok(c.undefined())
}

pub(crate) fn on_finish(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    finished_half(
        c,
        record,
        "writableFinished",
        "readable",
        "readableFinished",
    )?;
    Ok(c.undefined())
}

pub(crate) fn on_end(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    finished_half(
        c,
        record,
        "readableFinished",
        "writable",
        "writableFinished",
    )?;
    Ok(c.undefined())
}

pub(crate) fn on_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let error = arg(c, args, 0);
    invoke(c, record, &[error], false)?;
    Ok(c.undefined())
}

/// The stream's error, when either half holds a non-boolean one.
fn held_error(c: &mut Context<'_>, stream: RootId) -> Result<Option<RootId>, RootedError> {
    let mut errored = utils::writable_errored(c, stream)?;
    if !c.truthy_rooted(errored)? {
        errored = utils::readable_errored(c, stream)?;
    }
    let boolean = c
        .rooted_value(errored)
        .is_some_and(|value| value.as_bool().is_some());
    Ok((c.truthy_rooted(errored)? && !boolean).then_some(errored))
}

pub(crate) fn on_close(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    put_bool(c, record, "closed", true)?;
    let stream = get(c, record, "stream")?;
    if let Some(error) = held_error(c, stream)? {
        invoke(c, record, &[error], false)?;
        return Ok(c.undefined());
    }
    if super::super::truthy_member(c, record, "readable")?
        && !super::super::truthy_member(c, record, "readableFinished")?
        && is_readable_node_stream(c, stream, true)?
        && utils::is_readable_finished(c, stream, Some(false))? != Some(true)
    {
        let error = errors::create(c, StreamError::PrematureClose)?;
        invoke(c, record, &[error], false)?;
        return Ok(c.undefined());
    }
    if super::super::truthy_member(c, record, "writable")?
        && !super::super::truthy_member(c, record, "writableFinished")?
        && utils::is_writable_finished(c, stream, Some(false))? != Some(true)
    {
        let error = errors::create(c, StreamError::PrematureClose)?;
        invoke(c, record, &[error], false)?;
        return Ok(c.undefined());
    }
    invoke(c, record, &[], false)?;
    Ok(c.undefined())
}

pub(crate) fn on_closed(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    put_bool(c, record, "closed", true)?;
    let stream = get(c, record, "stream")?;
    match held_error(c, stream)? {
        Some(error) => invoke(c, record, &[error], false)?,
        None => invoke(c, record, &[], false)?,
    }
    Ok(c.undefined())
}

pub(crate) fn on_request(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let stream = get(c, record, "stream")?;
    let request = get(c, stream, "req")?;
    let onfinish = get(c, record, "onfinish")?;
    on(c, request, "finish", onfinish)?;
    Ok(c.undefined())
}

pub(crate) fn cleanup(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    cleanup_now(c, record)?;
    Ok(c.undefined())
}

fn cleanup_now(c: &mut Context<'_>, record: RootId) -> Result<(), RootedError> {
    put_bool(c, record, "cleaned", true)?;
    let stream = get(c, record, "stream")?;
    for (event, name) in [
        ("aborted", "onclose"),
        ("complete", "onfinish"),
        ("abort", "onclose"),
        ("request", "onrequest"),
    ] {
        let listener = get(c, record, name)?;
        remove_listener(c, stream, event, listener)?;
    }
    let request = get(c, stream, "req")?;
    if c.truthy_rooted(request)? {
        let onfinish = get(c, record, "onfinish")?;
        remove_listener(c, request, "finish", onfinish)?;
    }
    for (event, name) in [
        ("end", "onlegacyfinish"),
        ("close", "onlegacyfinish"),
        ("finish", "onfinish"),
        ("end", "onend"),
        ("error", "onerror"),
        ("close", "onclose"),
    ] {
        let listener = get(c, record, name)?;
        remove_listener(c, stream, event, listener)?;
    }
    Ok(())
}

pub(crate) fn abort(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record, signal] = captures(c)?;
    cleanup_now(c, record)?;
    let error = abort_error(
        c,
        ABORTED,
        AbortLayout::CauseFirst,
        Some(Cause::Reason(signal)),
        None,
    )?;
    invoke(c, record, &[error], true)?;
    Ok(c.undefined())
}
