//! `Readable.from`'s close path: `_destroy` closes the iterator, awaiting each step's settlement
//! before the stream's callback runs.

use super::super::next_tick;
use super::*;

/// `readable._destroy(error, cb)`: close the iterator, then call back on the next tick.
pub(crate) fn destroy(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
    let promise = c.pending_promise_rooted()?;
    let settle = c.null_object_rooted()?;
    put(c, settle, "record", record)?;
    put(c, settle, "promise", promise)?;
    put(c, settle, "error", error)?;
    close(c, settle)?;
    let fulfilled = closure(
        c,
        crate::host::shared_vm::operation!("streamFromClosed"),
        "",
        &[callback, error],
    )?;
    let rejected = closure(
        c,
        crate::host::shared_vm::operation!("streamFromCloseFailed"),
        "",
        &[callback, error],
    )?;
    await_then(c, promise, fulfilled, rejected)?;
    Ok(c.undefined())
}

pub(crate) fn closed(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [callback, error] = captures(c)?;
    next_tick(c, callback, &[error])?;
    Ok(c.undefined())
}

pub(crate) fn close_failed(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [callback, error] = captures(c)?;
    let failure = arg(c, args, 0);
    let delivered = if c.truthy_rooted(failure)? {
        failure
    } else {
        error
    };
    next_tick(c, callback, &[delivered])?;
    Ok(c.undefined())
}

/// `close(error)`: `iterator.throw(error)` when the stream failed, then `iterator.return()`,
/// awaiting each result's value; settles the record's promise.
fn close(c: &mut Context<'_>, settle: RootId) -> Result<(), RootedError> {
    let record = get(c, settle, "record")?;
    let iterator = get(c, record, "iterator")?;
    let error = get(c, settle, "error")?;
    let promise = get(c, settle, "promise")?;
    let throw = get(c, iterator, "throw")?;
    if !is_nullish(c, error) && c.is_callable_rooted(throw)? {
        match super::super::attempt(c.call_rooted(throw, iterator, &[error]))? {
            Ok(result) => {
                let fulfilled = closure(
                    c,
                    crate::host::shared_vm::operation!("streamFromThrown"),
                    "",
                    &[settle],
                )?;
                let rejected = closure(
                    c,
                    crate::host::shared_vm::operation!("streamFromCloseRejected"),
                    "",
                    &[settle],
                )?;
                await_then(c, result, fulfilled, rejected)?;
            }
            Err(thrown) => c.reject_promise_rooted(promise, thrown)?,
        }
        return Ok(());
    }
    close_return(c, settle)
}

fn close_return(c: &mut Context<'_>, settle: RootId) -> Result<(), RootedError> {
    let record = get(c, settle, "record")?;
    let iterator = get(c, record, "iterator")?;
    let promise = get(c, settle, "promise")?;
    let method = get(c, iterator, "return")?;
    if !c.is_callable_rooted(method)? {
        let undefined = c.undefined();
        return c.resolve_promise_rooted(promise, undefined);
    }
    match super::super::attempt(c.call_rooted(method, iterator, &[]))? {
        Ok(result) => {
            let fulfilled = closure(
                c,
                crate::host::shared_vm::operation!("streamFromReturned"),
                "",
                &[settle],
            )?;
            let rejected = closure(
                c,
                crate::host::shared_vm::operation!("streamFromCloseRejected"),
                "",
                &[settle],
            )?;
            await_then(c, result, fulfilled, rejected)
        }
        Err(thrown) => c.reject_promise_rooted(promise, thrown),
    }
}

pub(crate) fn close_rejected(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [settle] = captures(c)?;
    let error = arg(c, args, 0);
    let promise = get(c, settle, "promise")?;
    c.reject_promise_rooted(promise, error)?;
    Ok(c.undefined())
}

/// After `await iterator.throw(error)`: await its value, then return unless it finished.
pub(crate) fn thrown(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [settle] = captures(c)?;
    let result = arg(c, args, 0);
    let promise = get(c, settle, "promise")?;
    let (value, done) = match super::super::attempt(unpack(c, result))? {
        Ok((value, done)) => (value, c.boolean(done)),
        Err(failure) => {
            c.reject_promise_rooted(promise, failure)?;
            return Ok(c.undefined());
        }
    };
    let fulfilled = closure(
        c,
        crate::host::shared_vm::operation!("streamFromThrownValue"),
        "",
        &[settle, done],
    )?;
    let rejected = closure(
        c,
        crate::host::shared_vm::operation!("streamFromCloseRejected"),
        "",
        &[settle],
    )?;
    await_then(c, value, fulfilled, rejected)?;
    Ok(c.undefined())
}

pub(crate) fn thrown_value(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [settle, done] = captures(c)?;
    if c.truthy_rooted(done)? {
        let promise = get(c, settle, "promise")?;
        let undefined = c.undefined();
        c.resolve_promise_rooted(promise, undefined)?;
    } else {
        close_return(c, settle)?;
    }
    Ok(c.undefined())
}

/// After `await iterator.return()`: await its value, then settle.
pub(crate) fn returned(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [settle] = captures(c)?;
    let result = arg(c, args, 0);
    let promise = get(c, settle, "promise")?;
    let value = match super::super::attempt(get(c, result, "value"))? {
        Ok(value) => value,
        Err(failure) => {
            c.reject_promise_rooted(promise, failure)?;
            return Ok(c.undefined());
        }
    };
    let fulfilled = closure(
        c,
        crate::host::shared_vm::operation!("streamFromSettle"),
        "",
        &[promise],
    )?;
    let rejected = closure(
        c,
        crate::host::shared_vm::operation!("streamFromCloseRejected"),
        "",
        &[settle],
    )?;
    await_then(c, value, fulfilled, rejected)?;
    Ok(c.undefined())
}

pub(crate) fn settle(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [promise] = captures(c)?;
    let undefined = c.undefined();
    c.resolve_promise_rooted(promise, undefined)?;
    Ok(undefined)
}
