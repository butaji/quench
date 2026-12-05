//! The write callback (`onwrite`) and what follows a completed write: the error path, the
//! `afterWrite` ticks that release pending callbacks, and settling synchronous writes.

use super::buffer::error_buffer;
use super::*;

/// `onwriteError(stream, state, er, cb)`.
pub(super) fn on_write_error(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    error: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let pending = number(c, state, "pendingcb")?;
    put_number(c, state, "pendingcb", pending - 1.0)?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])?;
    error_buffer(c, state)?;
    error_or_destroy(c, stream, error, false)
}

/// `onwrite(stream, er)`: the callback `_write` receives as `state.onwrite`.
pub(crate) fn on_write(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream] = captures(c)?;
    let error = arg(c, args, 0);
    let state = state_of(c, stream)?;
    let field = bits(c, state)?;
    if field & EXPECT_WRITE_CB == 0 {
        let error = errors::create(c, StreamError::MultipleCallback)?;
        error_or_destroy(c, stream, error, false)?;
        return Ok(c.undefined());
    }
    let sync = field & SYNC != 0;
    let intrinsics = intrinsic(c, |i| *i)?;
    let callback = if field & WRITE_CB != 0 {
        get_slot(c, state, Slot::WriteCbValue)?
    } else {
        intrinsics.nop
    };
    let null = c.null();
    put_slot(c, state, Slot::WriteCbValue, null)?;
    change(c, state, 0, WRITE_CB | WRITING | EXPECT_WRITE_CB)?;
    let length = number(c, state, "length")?;
    let written = number(c, state, "writelen")?;
    put_number(c, state, "length", length - written)?;
    put_number(c, state, "writelen", 0.0)?;
    if c.truthy_rooted(error)? {
        on_write_failed(c, stream, state, error, callback, sync)?;
        return Ok(c.undefined());
    }
    if state::has(c, state, BUFFERED)? {
        clear_buffer(c, stream, state)?;
    }
    if !sync {
        after_write(c, stream, state, 1.0, callback)?;
        return Ok(c.undefined());
    }
    settle_sync_callback(c, stream, state, callback, intrinsics.nop)?;
    Ok(c.undefined())
}

/// A write that reported `error`: records it on the stream and its readable side, then fails the
/// callback, now or on the next tick.
fn on_write_failed(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    error: RootId,
    callback: RootId,
    sync: bool,
) -> Result<(), RootedError> {
    get(c, error, "stack")?;
    if !state::has(c, state, state::ERRORED)? {
        put_slot(c, state, Slot::ErroredValue, error)?;
        change(c, state, state::ERRORED, 0)?;
    }
    let readable = get(c, stream, "_readableState")?;
    if c.truthy_rooted(readable)? {
        let errored = get(c, readable, "errored")?;
        if !c.truthy_rooted(errored)? {
            put(c, readable, "errored", error)?;
        }
    }
    if sync {
        tick(c, Tick::OnWriteError, &[stream, state, error, callback])
    } else {
        on_write_error(c, stream, state, error, callback)
    }
}

/// `afterWrite(stream, state, count, cb)`.
pub(super) fn after_write(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    count: f64,
    callback: RootId,
) -> Result<(), RootedError> {
    let field = change(c, state, 0, AFTER_WRITE_PENDING)?;
    if field & (ENDING | NEED_DRAIN | state::DESTROYED) == NEED_DRAIN
        && number(c, state, "length")? == 0.0
    {
        change(c, state, 0, NEED_DRAIN)?;
        emit(c, stream, "drain", &[])?;
    }
    let null = c.null();
    let undefined = c.undefined();
    let mut remaining = count;
    while remaining > 0.0 {
        remaining -= 1.0;
        let pending = number(c, state, "pendingcb")?;
        put_number(c, state, "pendingcb", pending - 1.0)?;
        c.call_rooted(callback, undefined, &[null])?;
    }
    if state::has(c, state, state::DESTROYED)? {
        error_buffer(c, state)?;
    }
    if state::has(c, state, ENDING)? {
        finish_maybe(c, stream, state, true)?;
    }
    Ok(())
}

/// A synchronous write that needs no tick: one fewer pending callback.
fn settle_sync_write(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    let pending = number(c, state, "pendingcb")?;
    put_number(c, state, "pendingcb", pending - 1.0)?;
    if state::has(c, state, ENDING)? {
        finish_maybe(c, stream, state, true)?;
    }
    Ok(())
}

/// Joins a synchronous write to the pending `afterWrite` batch when that batch holds `callback`.
fn join_tick_info(
    c: &mut Context<'_>,
    state: RootId,
    field: u32,
    callback: RootId,
) -> Result<bool, RootedError> {
    if field & AFTER_WRITE_TICK_INFO == 0 {
        return Ok(false);
    }
    let info = get_slot(c, state, Slot::AfterWriteTickInfoValue)?;
    let held = get(c, info, "cb")?;
    if !c.strict_equal_rooted(held, callback)? {
        return Ok(false);
    }
    let count = number(c, info, "count")?;
    put_number(c, info, "count", count + 1.0)?;
    Ok(true)
}

/// Queues the `afterWrite` batch that calls a synchronously completed write's callback on the
/// next tick.
fn queue_after_write_batch(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let info = c.object_rooted()?;
    put_number(c, info, "count", 1.0)?;
    put(c, info, "cb", callback)?;
    put(c, info, "stream", stream)?;
    put(c, info, "state", state)?;
    put_slot(c, state, Slot::AfterWriteTickInfoValue, info)?;
    tick(c, Tick::AfterWriteBatch, &[info])?;
    change(c, state, AFTER_WRITE_PENDING | AFTER_WRITE_TICK_INFO, 0)?;
    Ok(())
}

/// Settles a write that completed synchronously: its callback is queued on a tick when one is
/// due, and otherwise the write is complete now.
fn settle_sync_callback(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    callback: RootId,
    nop: RootId,
) -> Result<(), RootedError> {
    let field = bits(c, state)?;
    let need_drain = field & NEED_DRAIN != 0 && number(c, state, "length")? == 0.0;
    let is_nop = c.strict_equal_rooted(callback, nop)?;
    // Node's `(state[kState] & kDestroyed !== 0)` binds as `state[kState] & 1`: the
    // object-mode bit.
    let need_tick = need_drain || field & state::OBJECT_MODE != 0 || !is_nop;
    if is_nop {
        if field & AFTER_WRITE_PENDING == 0 && need_tick {
            let count = c.number(1.0);
            tick(c, Tick::AfterWrite, &[stream, state, count, callback])?;
            change(c, state, AFTER_WRITE_PENDING, 0)?;
            return Ok(());
        }
        return settle_sync_write(c, stream, state);
    }
    if join_tick_info(c, state, field, callback)? {
        return Ok(());
    }
    if need_tick {
        queue_after_write_batch(c, stream, state, callback)
    } else {
        settle_sync_write(c, stream, state)
    }
}

pub(crate) fn after_write_tick_info(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let info = arg(c, args, 0);
    let stream = get(c, info, "stream")?;
    let state = get(c, info, "state")?;
    let count = number(c, info, "count")?;
    let callback = get(c, info, "cb")?;
    change(c, state, 0, AFTER_WRITE_TICK_INFO)?;
    let null = c.null();
    put_slot(c, state, Slot::AfterWriteTickInfoValue, null)?;
    after_write(c, stream, state, count, callback)?;
    Ok(c.undefined())
}
