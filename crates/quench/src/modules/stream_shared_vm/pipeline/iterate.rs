//! `pumpToNode`'s loop: each `next()` of the iterator, the value it yields awaited or the
//! result it returns, the write of each chunk with its wait for drain, and the close of the
//! iterator when the body throws.

use quench_runtime::{RootId, RootedError};

use super::pump::{fail, succeed, wait};
use crate::modules::js::{Context, Outcome, arg, call_method, captures, closure, get, is_nullish};
use crate::modules::stream_shared_vm::{attempt, await_then, iterator_result, put_bool};

/// The loop's `iterator.next()`.
pub(super) fn next(c: &mut Context<'_>, pump: RootId) -> Result<(), RootedError> {
    let iterator = get(c, pump, "iterator")?;
    let result = match attempt(call_method(c, iterator, "next", &[]))? {
        Ok(result) => result,
        Err(thrown) => return fail(c, pump, thrown),
    };
    let synchronous = get(c, pump, "sync")?;
    if c.truthy_rooted(synchronous)? {
        return sync_step(c, pump, result);
    }
    let fulfilled = closure(
        c,
        crate::host::shared_vm::operation!("streamPumpResult"),
        "",
        &[pump],
    )?;
    let rejected = closure(
        c,
        crate::host::shared_vm::operation!("streamPumpFailed"),
        "",
        &[pump],
    )?;
    await_then(c, result, fulfilled, rejected)
}

/// A sync iterator's result: its value is awaited, and the await carries the loop's step.
fn sync_step(c: &mut Context<'_>, pump: RootId, result: RootId) -> Result<(), RootedError> {
    let step = attempt((|| {
        let done = get(c, result, "done")?;
        let done = c.truthy_rooted(done)?;
        let value = get(c, result, "value")?;
        Ok((done, value))
    })())?;
    match step {
        Ok((done, value)) => {
            let done = c.boolean(done);
            let fulfilled = closure(
                c,
                crate::host::shared_vm::operation!("streamPumpSyncValue"),
                "",
                &[pump, done],
            )?;
            let rejected = closure(
                c,
                crate::host::shared_vm::operation!("streamPumpFailed"),
                "",
                &[pump],
            )?;
            await_then(c, value, fulfilled, rejected)
        }
        Err(thrown) => fail(c, pump, thrown),
    }
}

pub(crate) fn pump_result(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [pump] = captures(c)?;
    let result = arg(c, args, 0);
    let step = attempt((|| {
        if !c.is_object_rooted(result)? {
            let error = c.type_error_rooted("Iterator result is not an object")?;
            return Err(c.throw(error));
        }
        let done = get(c, result, "done")?;
        let done = c.truthy_rooted(done)?;
        let value = get(c, result, "value")?;
        Ok((done, value))
    })())?;
    match step {
        Ok((true, _)) => after_loop(c, pump)?,
        Ok((false, value)) => body(c, pump, value)?,
        Err(thrown) => fail(c, pump, thrown)?,
    }
    Ok(c.undefined())
}

/// A sync iterator's awaited value: `CreateAsyncFromSyncIterator` settles its own promise
/// with the result, which the loop awaits in turn.
pub(crate) fn pump_sync_value(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [pump, done] = captures(c)?;
    let value = arg(c, args, 0);
    let done = c.truthy_rooted(done)?;
    let result = iterator_result(c, value, done)?;
    let fulfilled = closure(
        c,
        crate::host::shared_vm::operation!("streamPumpResult"),
        "",
        &[pump],
    )?;
    let rejected = closure(
        c,
        crate::host::shared_vm::operation!("streamPumpFailed"),
        "",
        &[pump],
    )?;
    await_then(c, result, fulfilled, rejected)?;
    Ok(c.undefined())
}

/// The loop body: write the chunk, waiting for drain when the writable asks.
fn body(c: &mut Context<'_>, pump: RootId, chunk: RootId) -> Result<(), RootedError> {
    let writable = get(c, pump, "writable")?;
    match attempt(call_method(c, writable, "write", &[chunk]))? {
        Ok(more) if c.truthy_rooted(more)? => next(c, pump),
        Ok(_) => wait(
            c,
            pump,
            crate::host::shared_vm::operation!("streamPumpNext"),
        ),
        Err(thrown) => body_failed_now(c, pump, thrown),
    }
}

/// A throw from the loop body: close the iterator (awaiting its `return()`), then catch.
pub(crate) fn pump_body_failed(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [pump] = captures(c)?;
    let error = arg(c, args, 0);
    body_failed_now(c, pump, error)?;
    Ok(c.undefined())
}

fn body_failed_now(c: &mut Context<'_>, pump: RootId, error: RootId) -> Result<(), RootedError> {
    let iterator = get(c, pump, "iterator")?;
    let opened = !is_nullish(c, iterator) && {
        let finished = get(c, pump, "loopDone")?;
        !c.truthy_rooted(finished)?
    };
    if opened {
        let method = get(c, iterator, "return")?;
        if c.is_callable_rooted(method)? {
            if let Ok(result) = attempt(c.call_rooted(method, iterator, &[]))? {
                let after = closure(
                    c,
                    crate::host::shared_vm::operation!("streamPumpClosed"),
                    "",
                    &[pump, error],
                )?;
                return await_then(c, result, after, after);
            }
        }
    }
    fail(c, pump, error)
}

/// After the loop: end the writable and wait for it to finish.
fn after_loop(c: &mut Context<'_>, pump: RootId) -> Result<(), RootedError> {
    put_bool(c, pump, "loopDone", true)?;
    let end = get(c, pump, "end")?;
    if !c.truthy_rooted(end)? {
        return succeed(c, pump);
    }
    let writable = get(c, pump, "writable")?;
    if let Err(thrown) = attempt(call_method(c, writable, "end", &[]))? {
        return fail(c, pump, thrown);
    }
    wait(
        c,
        pump,
        crate::host::shared_vm::operation!("streamPumpEnded"),
    )
}
