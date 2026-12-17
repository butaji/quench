//! `ReadableStream.from(iterable)`: the async iterator record, its pulls and its cancel.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// An iterator record: `{ iterator, next }`, and whether it wraps a sync iterator.
mod iterator_record {
    pub(crate) use crate::modules::keys::ITERATOR;
    pub(crate) use crate::modules::keys::NEXT;
    pub(crate) use crate::modules::keys::SYNC;
}

/// `ReadableStream.from(iterable)`.
pub(crate) fn from(c: &mut Context<'_>, iterable: RootId) -> Outcome {
    let iterator = get_async_iterator(c, iterable)?;
    let stream_cell = record(c, &[], &[])?;
    let pull = function(c, Member::FromPull, "", &[iterator, stream_cell])?;
    let cancel = function(c, Member::FromCancel, "", &[iterator])?;
    let undefined = c.undefined();
    let stream = create_readable(c, undefined, pull, cancel, 0.0, undefined)?;
    put(c, stream_cell, STREAM, stream)?;
    get(c, stream, SELF)
}

/// `getIterator(obj, 'async')`.
fn get_async_iterator(c: &mut Context<'_>, iterable: RootId) -> Outcome {
    let not_iterable = |c: &mut Context<'_>| throw(c, WebError::NotIterable(iterable));
    if is_nullish(c, iterable) {
        return Err(not_iterable(c));
    }
    let async_key = intrinsic(c, key::ASYNC_ITERATOR_KEY)?;
    let method = c.get_property_rooted(iterable, async_key)?;
    let (method, sync) = if is_nullish(c, method) {
        let global = c.global_root()?;
        let symbol = get(c, global, "Symbol")?;
        let sync_key = get(c, symbol, "iterator")?;
        let method = c.get_property_rooted(iterable, sync_key)?;
        if is_undefined(c, method) {
            return Err(not_iterable(c));
        }
        (method, true)
    } else {
        (method, false)
    };
    let iterator = c.call_rooted(method, iterable, &[])?;
    ensure(
        !(!c.is_object_rooted(iterator)? || is_nullish(c, iterator)),
        || {
            throw(
                c,
                WebError::InvalidState("The iterator method must return an object"),
            )
        },
    )?;
    let next = get(c, iterator, iterator_record::NEXT)?;
    let sync = c.boolean(sync);
    record(
        c,
        &[
            iterator_record::ITERATOR,
            iterator_record::NEXT,
            iterator_record::SYNC,
        ],
        &[iterator, next, sync],
    )
}

/// `iteratorNext(record)`: the next result, or for a sync iterator the promise of it with
/// its value awaited (`CreateAsyncFromSyncIterator`).
fn iterator_next(c: &mut Context<'_>, iterator: RootId) -> Outcome {
    let target = get(c, iterator, iterator_record::ITERATOR)?;
    let next = get(c, iterator, iterator_record::NEXT)?;
    let result = c.call_rooted(next, target, &[])?;
    ensure(
        !(!c.is_object_rooted(result)? || is_nullish(c, result)),
        || {
            throw(
                c,
                WebError::InvalidState("The iterator.next() method must return an object"),
            )
        },
    )?;
    if !flag(c, iterator, iterator_record::SYNC)? {
        return Ok(result);
    }
    let done = get(c, result, "done")?;
    let value = get(c, result, VALUE)?;
    let value = resolved(c, value)?;
    upon(c, value, Some(Member::FromSyncNext), None, &[done])
}

pub(super) fn from_pull(c: &mut Context<'_>, iterator: RootId, stream_cell: RootId) -> Outcome {
    let promise = deferred(c)?;
    match attempt(iterator_next(c, iterator))? {
        Ok(result) => {
            let result = resolved(c, result)?;
            let pulled = upon(c, result, Some(Member::FromPulled), None, &[stream_cell])?;
            c.resolve_promise_rooted(promise, pulled)?;
        }
        Err(error) => c.reject_promise_rooted(promise, error)?,
    }
    Ok(promise)
}

pub(super) fn from_pulled(c: &mut Context<'_>, stream_cell: RootId, result: RootId) -> Outcome {
    ensure(
        !(!c.is_object_rooted(result)? || is_nullish(c, result)),
        || {
            throw(
                c,
                WebError::InvalidState(
                    "The promise returned by the iterator.next() method must fulfill with an object",
                ),
            )
        },
    )?;
    let stream = get(c, stream_cell, STREAM)?;
    let controller = get(c, stream, CONTROLLER)?;
    let done = get(c, result, "done")?;
    if c.truthy_rooted(done)? {
        default_controller_close(c, controller)?;
    } else {
        let value = get(c, result, VALUE)?;
        default_controller_enqueue(c, controller, value)?;
    }
    Ok(c.undefined())
}

pub(super) fn from_cancel(c: &mut Context<'_>, iterator: RootId, reason: RootId) -> Outcome {
    let promise = deferred(c)?;
    let target = get(c, iterator, iterator_record::ITERATOR)?;
    let outcome = attempt((|| {
        let method = get(c, target, "return")?;
        if is_undefined(c, method) {
            return resolved_undefined(c);
        }
        let result = c.call_rooted(method, target, &[reason])?;
        let result = resolved(c, result)?;
        upon(c, result, Some(Member::FromCanceled), None, &[])
    })())?;
    match outcome {
        Ok(value) => c.resolve_promise_rooted(promise, value)?,
        Err(error) => c.reject_promise_rooted(promise, error)?,
    }
    Ok(promise)
}

/// The `return()` result a cancel's reaction receives: it must be an object.
pub(super) fn from_canceled(c: &mut Context<'_>, result: RootId) -> Outcome {
    ensure(
        !(!c.is_object_rooted(result)? || is_nullish(c, result)),
        || {
            throw(
                c,
                WebError::InvalidState(
                    "The promise returned by the iterator.return() method must fulfill with an object",
                ),
            )
        },
    )?;
    Ok(c.undefined())
}
