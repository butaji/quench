//! `pipe`'s shutdown: the action that ends a pipe (abort, cancel or close) once the current
//! write has settled, the `Promise.all` aggregate and the release of the pipe's reader and writer.

use super::*;

/// `shutdownWithAnAction(action)`: runs `action` once no write is in flight.
pub(super) fn shutdown_with_action(
    c: &mut Context<'_>,
    pipe: RootId,
    action: Action,
    action_error: RootId,
    rejected: bool,
    original: RootId,
) -> Done {
    if flag(c, pipe, SHUTTING_DOWN)? {
        return Ok(());
    }
    put_flag(c, pipe, SHUTTING_DOWN, true)?;
    let action = c.number(action as usize as f64);
    let rejected = c.boolean(rejected);
    let dest = get(c, pipe, DEST)?;
    if writable::state(c, dest)? == writable::State::Writable
        && !writable::close_queued_or_in_flight(c, dest)?
    {
        let waited = wait_for_current_write(c, pipe)?;
        upon(
            c,
            waited,
            Some(Member::ShutdownWritten),
            Some(Member::ShutdownFailed),
            &[pipe, action, action_error, rejected, original],
        )?;
        return Ok(());
    }
    complete(c, pipe, action, action_error, rejected, original)
}

/// `complete()`: run the action, then finalize.
pub(super) fn complete(
    c: &mut Context<'_>,
    pipe: RootId,
    action: RootId,
    action_error: RootId,
    was_rejected: RootId,
    original: RootId,
) -> Done {
    let action = Action::ALL[c.to_number(action)? as usize];
    let result = match attempt(perform(c, pipe, action, action_error))? {
        Ok(result) => result,
        Err(error) => rejected(c, error)?,
    };
    upon(
        c,
        result,
        Some(Member::ActionDone),
        Some(Member::ActionFailed),
        &[pipe, was_rejected, original],
    )
    .map(drop)
}

fn perform(c: &mut Context<'_>, pipe: RootId, action: Action, error: RootId) -> Outcome {
    let source = get(c, pipe, SOURCE)?;
    let dest = get(c, pipe, DEST)?;
    match action {
        Action::AbortDest => writable::abort(c, dest, error),
        Action::CancelSource => readable::cancel(c, source, error),
        Action::CloseDest => {
            let writer = get(c, pipe, WRITER)?;
            writable::close_with_error_propagation(c, writer)
        }
        Action::Signal => {
            let mut actions = Vec::new();
            if !flag(c, pipe, PREVENT_ABORT)? {
                actions.push(if writable::state(c, dest)? == writable::State::Writable {
                    writable::abort(c, dest, error)?
                } else {
                    resolved_undefined(c)?
                });
            }
            if !flag(c, pipe, PREVENT_CANCEL)? {
                actions.push(
                    if readable::state(c, source)? == readable::State::Readable {
                        readable::cancel(c, source, error)?
                    } else {
                        resolved_undefined(c)?
                    },
                );
            }
            all(c, &actions)
        }
    }
}

/// `Promise.all(promises)` over native promises, fulfilled with `undefined`.
pub(crate) fn all(c: &mut Context<'_>, promises: &[RootId]) -> Outcome {
    let promise = deferred(c)?;
    if promises.is_empty() {
        settle_undefined(c, promise)?;
        return Ok(promise);
    }
    let remaining = c.number(promises.len() as f64);
    let aggregate = record(c, &[PROMISE, REMAINING], &[promise, remaining])?;
    for &each in promises {
        upon(
            c,
            each,
            Some(Member::AllFulfilled),
            Some(Member::AllRejected),
            &[aggregate],
        )?;
    }
    Ok(promise)
}

/// `shutdown(rejected, error)`: finalizes at once, or once the current write has settled.
pub(super) fn shutdown(c: &mut Context<'_>, pipe: RootId, rejected: bool, error: RootId) -> Done {
    if flag(c, pipe, SHUTTING_DOWN)? {
        return Ok(());
    }
    put_flag(c, pipe, SHUTTING_DOWN, true)?;
    let dest = get(c, pipe, DEST)?;
    if writable::state(c, dest)? == writable::State::Writable
        && !writable::close_queued_or_in_flight(c, dest)?
    {
        let waited = wait_for_current_write(c, pipe)?;
        let rejected = c.boolean(rejected);
        let action = c.undefined();
        upon(
            c,
            waited,
            Some(Member::ShutdownWritten),
            Some(Member::ShutdownFailed),
            &[pipe, action, action, rejected, error],
        )?;
        return Ok(());
    }
    finalize(c, pipe, rejected, error)
}

/// Releases the pipe's writer and reader, removes its abort listener and settles its promise.
pub(super) fn finalize(c: &mut Context<'_>, pipe: RootId, rejected: bool, error: RootId) -> Done {
    let writer = get(c, pipe, WRITER)?;
    writable::writer_release(c, writer)?;
    let reader = get(c, pipe, READER)?;
    readable::generic_release(c, reader)?;
    let listener = get(c, pipe, LISTENER)?;
    if !is_undefined(c, listener) {
        let signal = get(c, pipe, SIGNAL)?;
        let kind = c.string_rooted("abort");
        let remove = get(c, signal, "removeEventListener")?;
        c.call_rooted(remove, signal, &[kind, listener])?;
    }
    let promise = get(c, pipe, PROMISE)?;
    if rejected {
        fail(c, promise, error)
    } else {
        settle_undefined(c, promise)
    }
}
