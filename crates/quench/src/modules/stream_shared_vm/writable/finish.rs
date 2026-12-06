//! The end and finish protocol: the final chunk and ending state `Writable.prototype.end` settles,
//! `prefinish` and `_final`, and `finish`, which emits `finish` and may destroy the stream.

use super::*;

/// The error `end`'s own chunk write failed with, when a chunk was given.
pub(super) fn write_final_chunk(
    c: &mut Context<'_>,
    this: RootId,
    chunk: RootId,
    encoding: RootId,
) -> Result<Option<RootId>, RootedError> {
    if is_nullish(c, chunk) {
        return Ok(None);
    }
    let undefined = c.undefined();
    Ok(match write_chunk(c, this, chunk, encoding, undefined)? {
        Written::Failed(failure) => Some(failure),
        Written::More(_) => None,
    })
}

/// Ends a writable that is not yet ending: the error `end` fails with when it cannot end.
pub(super) fn end_stream(
    c: &mut Context<'_>,
    this: RootId,
    state: RootId,
) -> Result<Option<RootId>, RootedError> {
    let field = bits(c, state)?;
    if field & (ENDING | state::ERRORED) == 0 {
        change(c, state, ENDING, 0)?;
        finish_maybe(c, this, state, true)?;
        change(c, state, ENDED, 0)?;
        Ok(None)
    } else if field & FINISHED != 0 {
        Ok(Some(errors::create(
            c,
            StreamError::AlreadyFinished("end"),
        )?))
    } else if field & state::DESTROYED != 0 {
        Ok(Some(errors::create(c, StreamError::Destroyed("end"))?))
    } else {
        Ok(None)
    }
}

/// Runs `end`'s callback once the stream finishes, or on the next tick with the error or `null`.
pub(super) fn settle_end_callback(
    c: &mut Context<'_>,
    state: RootId,
    callback: RootId,
    error: Option<RootId>,
) -> Result<(), RootedError> {
    if !c.is_callable_rooted(callback)? {
        return Ok(());
    }
    let field = bits(c, state)?;
    if let Some(error) = error {
        next_tick(c, callback, &[error])?;
    } else if field & state::ERRORED != 0 {
        let errored = get_slot(c, state, Slot::ErroredValue)?;
        next_tick(c, callback, &[errored])?;
    } else if field & FINISHED != 0 {
        let null = c.null();
        next_tick(c, callback, &[null])?;
    } else {
        change(c, state, ON_FINISHED, 0)?;
        let mut list = get_slot(c, state, Slot::OnFinishedValue)?;
        if is_nullish(c, list) {
            list = c.array_rooted(&[])?;
            put_slot(c, state, Slot::OnFinishedValue, list)?;
        }
        call_method(c, list, "push", &[callback])?;
    }
    Ok(())
}

/// `needFinish(state)`.
fn need_finish(c: &mut Context<'_>, state: RootId) -> Result<bool, RootedError> {
    let mask = ENDING
        | state::DESTROYED
        | state::CONSTRUCTED
        | FINISHED
        | WRITING
        | state::ERROR_EMITTED
        | state::CLOSE_EMITTED
        | state::ERRORED
        | BUFFERED;
    Ok(bits(c, state)? & mask == ENDING | state::CONSTRUCTED && number(c, state, "length")? == 0.0)
}

/// `onFinish(err)`: the callback `_final` receives.
pub(crate) fn on_final(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, state] = captures(c)?;
    let error = arg(c, args, 0);
    on_finish(c, stream, state, error)?;
    Ok(c.undefined())
}

fn on_finish(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if state::has(c, state, PREFINISHED)? {
        let error = if is_nullish(c, error) {
            errors::create(c, StreamError::MultipleCallback)?
        } else {
            error
        };
        return error_or_destroy(c, stream, error, false);
    }
    let pending = number(c, state, "pendingcb")?;
    put_number(c, state, "pendingcb", pending - 1.0)?;
    if c.truthy_rooted(error)? {
        call_finished_callbacks(c, state, error)?;
        let sync = state::has(c, state, SYNC)?;
        return error_or_destroy(c, stream, error, sync);
    }
    if need_finish(c, state)? {
        change(c, state, PREFINISHED, 0)?;
        emit(c, stream, "prefinish", &[])?;
        let pending = number(c, state, "pendingcb")?;
        put_number(c, state, "pendingcb", pending + 1.0)?;
        tick(c, Tick::Finish, &[stream, state])?;
    }
    Ok(())
}

/// `prefinish(stream, state)`: run `_final`, or emit `prefinish` directly.
fn prefinish(c: &mut Context<'_>, stream: RootId, state: RootId) -> Result<(), RootedError> {
    let field = bits(c, state)?;
    if field & (PREFINISHED | FINAL_CALLED) != 0 {
        return Ok(());
    }
    let final_method = get(c, stream, "_final")?;
    if c.is_callable_rooted(final_method)? && field & state::DESTROYED == 0 {
        change(c, state, FINAL_CALLED | SYNC, 0)?;
        let pending = number(c, state, "pendingcb")?;
        put_number(c, state, "pendingcb", pending + 1.0)?;
        let callback = closure(
            c,
            crate::host::shared_vm::operation!("streamOnFinal"),
            "",
            &[stream, state],
        )?;
        let result = c.call_rooted(final_method, stream, &[callback]);
        if let Err(thrown) = attempt(result)? {
            on_finish(c, stream, state, thrown)?;
        }
        change(c, state, 0, SYNC)?;
    } else {
        change(c, state, FINAL_CALLED | PREFINISHED, 0)?;
        emit(c, stream, "prefinish", &[])?;
    }
    Ok(())
}

/// `finishMaybe(stream, state, sync)`.
pub(super) fn finish_maybe(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    sync: bool,
) -> Result<(), RootedError> {
    if !need_finish(c, state)? {
        return Ok(());
    }
    prefinish(c, stream, state)?;
    if number(c, state, "pendingcb")? != 0.0 {
        return Ok(());
    }
    if sync {
        let pending = number(c, state, "pendingcb")?;
        put_number(c, state, "pendingcb", pending + 1.0)?;
        tick(c, Tick::FinishIfNeeded, &[stream, state])
    } else if need_finish(c, state)? {
        let pending = number(c, state, "pendingcb")?;
        put_number(c, state, "pendingcb", pending + 1.0)?;
        finish(c, stream, state)
    } else {
        Ok(())
    }
}

pub(crate) fn finish_if_needed_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, state) = (arg(c, args, 0), arg(c, args, 1));
    if need_finish(c, state)? {
        finish(c, stream, state)?;
    } else {
        let pending = number(c, state, "pendingcb")?;
        put_number(c, state, "pendingcb", pending - 1.0)?;
    }
    Ok(c.undefined())
}

pub(crate) fn finish_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, state) = (arg(c, args, 0), arg(c, args, 1));
    finish(c, stream, state)?;
    Ok(c.undefined())
}

/// `finish(stream, state)`.
fn finish(c: &mut Context<'_>, stream: RootId, state: RootId) -> Result<(), RootedError> {
    let pending = number(c, state, "pendingcb")?;
    put_number(c, state, "pendingcb", pending - 1.0)?;
    change(c, state, FINISHED, 0)?;
    let null = c.null();
    call_finished_callbacks(c, state, null)?;
    emit(c, stream, "finish", &[])?;
    if !state::has(c, state, state::AUTO_DESTROY)? {
        return Ok(());
    }
    let readable = get(c, stream, "_readableState")?;
    let destroy = if c.truthy_rooted(readable)? {
        let auto = get(c, readable, "autoDestroy")?;
        let ended = get(c, readable, "endEmitted")?;
        let flag = get(c, readable, "readable")?;
        let no = c.boolean(false);
        c.truthy_rooted(auto)? && (c.truthy_rooted(ended)? || c.strict_equal_rooted(flag, no)?)
    } else {
        true
    };
    if destroy {
        call_method(c, stream, "destroy", &[])?;
    }
    Ok(())
}

/// `callFinishedCallbacks(state, err)`.
pub(super) fn call_finished_callbacks(
    c: &mut Context<'_>,
    state: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if !state::has(c, state, ON_FINISHED)? {
        return Ok(());
    }
    let callbacks = get_slot(c, state, Slot::OnFinishedValue)?;
    let null = c.null();
    put_slot(c, state, Slot::OnFinishedValue, null)?;
    change(c, state, 0, ON_FINISHED)?;
    let undefined = c.undefined();
    for callback in c.array_like_values_rooted(callbacks)? {
        c.call_rooted(callback, undefined, &[error])?;
    }
    Ok(())
}
