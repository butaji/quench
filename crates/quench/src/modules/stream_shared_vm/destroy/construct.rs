//! `internal/streams/construct`: a stream's construction, which holds both halves unconstructed
//! until its `_construct` calls back.

use super::super::errors::StreamError;
use super::super::{emit_key, get_slot, next_tick};
use super::*;
use crate::modules::js::is_nullish;

/// `construct(stream, cb)`: run `_construct` on the next tick, holding both halves
/// unconstructed until it calls back.
pub(crate) fn construct(
    c: &mut Context<'_>,
    stream: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let method = get(c, stream, "_construct")?;
    if !c.is_callable_rooted(method)? {
        return Ok(());
    }
    let halves = Halves::of(c, stream)?;
    for half in halves.each() {
        change(c, half, 0, state::CONSTRUCTED)?;
    }
    let key = intrinsic(c, |i| i.slot(Slot::Construct))?;
    call_method(c, stream, "once", &[key, callback])?;
    let count = call_method(c, stream, "listenerCount", &[key])?;
    if c.to_number(count)? > 1.0 {
        return Ok(());
    }
    tick(c, Tick::Construct, &[stream])
}

/// `construct(stream, cb)`, as the destroy module exports it.
pub(crate) fn construct_export(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, callback) = (arg(c, args, 0), arg(c, args, 1));
    construct(c, stream, callback)?;
    Ok(c.undefined())
}

/// `constructNT(stream)`.
pub(crate) fn construct_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let stream = arg(c, args, 0);
    let no = c.boolean(false);
    let on_construct = closure(
        c,
        crate::host::shared_vm::operation!("streamOnConstruct"),
        "onConstruct",
        &[stream, no],
    )?;
    let done = closure(
        c,
        crate::host::shared_vm::operation!("streamConstructDone"),
        "",
        &[on_construct],
    )?;
    let result = call_method(c, stream, "_construct", &[done]);
    if let Err(thrown) = attempt(result)? {
        next_tick(c, on_construct, &[thrown])?;
    }
    Ok(c.undefined())
}

/// The callback `_construct` receives: settles on the next tick.
pub(crate) fn construct_done(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [on_construct] = captures(c)?;
    let error = arg(c, args, 0);
    next_tick(c, on_construct, &[error])?;
    Ok(c.undefined())
}

/// `onConstruct(err)`.
pub(crate) fn on_construct(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, called] = captures(c)?;
    let error = arg(c, args, 0);
    if c.truthy_rooted(called)? {
        let error = if is_nullish(c, error) {
            errors::create(c, StreamError::MultipleCallback)?
        } else {
            error
        };
        error_or_destroy(c, stream, error, false)?;
        return Ok(c.undefined());
    }
    let yes = c.boolean(true);
    set_capture(c, 1, yes)?;
    let halves = Halves::of(c, stream)?;
    halves.set(c, state::CONSTRUCTED)?;
    let destroyed = match halves.primary() {
        Some(primary) => {
            let value = get(c, primary, "destroyed")?;
            c.truthy_rooted(value)?
        }
        None => false,
    };
    let intrinsics = intrinsic(c, |i| *i)?;
    if destroyed {
        emit_key(c, stream, intrinsics.slot(Slot::Destroy), &[error])?;
    } else if c.truthy_rooted(error)? {
        error_or_destroy(c, stream, error, true)?;
    } else {
        emit_key(c, stream, intrinsics.slot(Slot::Construct), &[])?;
    }
    Ok(c.undefined())
}

/// The construction callback a stream's constructor passes: each state's `kOnConstructed`.
pub(crate) fn on_constructed(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [stream] = captures(c)?;
    let halves = Halves::of(c, stream)?;
    for half in [halves.readable, halves.writable].into_iter().flatten() {
        let method = get_slot(c, half, Slot::OnConstructed)?;
        c.call_rooted(method, half, &[stream])?;
    }
    Ok(c.undefined())
}

/// Runs `construct` with the `kOnConstructed` callback when the stream has `_construct`.
pub(crate) fn construct_if_defined(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let method = get(c, stream, "_construct")?;
    if is_nullish(c, method) {
        return Ok(());
    }
    let callback = closure(
        c,
        crate::host::shared_vm::operation!("streamOnConstructed"),
        "",
        &[stream],
    )?;
    construct(c, stream, callback)
}
