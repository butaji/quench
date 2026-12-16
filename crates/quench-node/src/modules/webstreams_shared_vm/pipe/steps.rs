//! `pipe`'s step loop: `run()` and `step()`, the pipe's read request and the wait for the
//! current write.

use super::*;

/// `run()`: `while (!await step());`.
pub(super) fn run(c: &mut Context<'_>, pipe: RootId) -> Outcome {
    let promise = deferred(c)?;
    run_step(c, pipe, promise)?;
    Ok(promise)
}

pub(super) fn run_step(c: &mut Context<'_>, pipe: RootId, run: RootId) -> Done {
    let step = step(c, pipe)?;
    upon(
        c,
        step,
        Some(Member::Stepped),
        Some(Member::RunFailed),
        &[pipe, run],
    )
    .map(drop)
}

/// `step()`, an async function.
fn step(c: &mut Context<'_>, pipe: RootId) -> Outcome {
    let promise = deferred(c)?;
    if flag(c, pipe, SHUTTING_DOWN)? {
        let done = c.boolean(true);
        c.resolve_promise_rooted(promise, done)?;
        return Ok(promise);
    }
    let writer = get(c, pipe, WRITER)?;
    let ready = get(c, writer, READY)?;
    let ready = resolved(c, ready)?;
    upon(
        c,
        ready,
        Some(Member::StepReady),
        Some(Member::StepFailed),
        &[pipe, promise],
    )?;
    Ok(promise)
}

/// The pipe's read request's chunk steps.
pub(crate) fn read_chunk(c: &mut Context<'_>, request: RootId, chunk: RootId) -> Done {
    let pipe = get(c, request, request::PIPE)?;
    let writer = get(c, request, request::WRITER)?;
    let write = writable::writer_write(c, writer, chunk)?;
    put(c, pipe, CURRENT_WRITE, write)?;
    mark_handled(c, write)?;
    let promise = get(c, request, PROMISE)?;
    let done = c.boolean(false);
    settle(c, promise, done)
}

/// `waitForCurrentWrite()`, an async function.
pub(super) fn wait_for_current_write(c: &mut Context<'_>, pipe: RootId) -> Outcome {
    let promise = deferred(c)?;
    let write = get(c, pipe, CURRENT_WRITE)?;
    let awaited = resolved(c, write)?;
    upon(
        c,
        awaited,
        Some(Member::WaitWritten),
        Some(Member::WaitFailed),
        &[pipe, promise, write],
    )?;
    Ok(promise)
}
