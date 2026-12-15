//! The async iterator over an interface's lines (`rl[Symbol.asyncIterator]()`): a pull queue
//! fed by the interface's `line`, `error` and `close` events.

use super::slot::Slot;
use super::{invalid_type, ITERATOR_HIGH_WATER_MARK};
use crate::modules::js::{
    arg, captures, closure, get_slot, is_undefined, put, put_slot, Context, Outcome,
};
use crate::modules::pull_queue::{Flow, PullQueue};
use quench_runtime::{RootId, RootedError};

/// `rl[Symbol.asyncIterator]()`: one iterator per interface.
pub(crate) fn async_iterator(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let existing = get_slot(c, this, Slot::LineObjectStream)?;
    if !is_undefined(c, existing) {
        return Ok(existing);
    }
    let queue = iterator_queue_for(c, this)?;
    let iterator = iterator_object(c, queue.state)?;
    put_slot(c, this, Slot::LineObjectStream, iterator)?;
    Ok(iterator)
}

/// A new iterator's queue, listening on `this` for its lines, errors and close.
fn iterator_queue_for(c: &mut Context<'_>, this: RootId) -> Result<PullQueue, RootedError> {
    let queue = PullQueue::new(
        c,
        this,
        Flow::Property,
        ITERATOR_HIGH_WATER_MARK,
        ITERATOR_HIGH_WATER_MARK,
    )?;
    let on_line = closure(
        c,
        crate::host::shared_vm::operation!("readlineIteratorLine"),
        "eventHandler",
        &[queue.state],
    )?;
    let on_error = closure(
        c,
        crate::host::shared_vm::operation!("readlineIteratorError"),
        "errorHandler",
        &[queue.state],
    )?;
    let on_close = closure(
        c,
        crate::host::shared_vm::operation!("readlineIteratorClose"),
        "closeHandler",
        &[queue.state],
    )?;
    for (event, handler) in [("line", on_line), ("error", on_error), ("close", on_close)] {
        let name = c.string_rooted(event);
        queue.listen(c, name, handler)?;
    }
    Ok(queue)
}

/// The iterator object: its `next`, `return` and `throw`, and itself as its async iterator.
fn iterator_object(c: &mut Context<'_>, state: RootId) -> Outcome {
    let iterator = c.object_rooted()?;
    for (name, operation) in [
        (
            "next",
            crate::host::shared_vm::operation!("readlineIteratorNext"),
        ),
        (
            "return",
            crate::host::shared_vm::operation!("readlineIteratorReturn"),
        ),
        (
            "throw",
            crate::host::shared_vm::operation!("readlineIteratorThrow"),
        ),
    ] {
        let method = closure(c, operation, name, &[state])?;
        put(c, iterator, name, method)?;
    }
    let itself = c.host_function_named(
        crate::host::shared_vm::operation!("readlineIteratorSelf"),
        "[Symbol.asyncIterator]",
    )?;
    let key = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.slot(crate::modules::stream_shared_vm::Slot::AsyncIterator)
    })?;
    c.set_property_rooted(iterator, key, itself, iterator)?;
    Ok(iterator)
}

pub(crate) fn iterator_self(_: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    Ok(this)
}

/// The queue of the running iterator handler.
fn queue(c: &mut Context<'_>) -> Result<PullQueue, RootedError> {
    let [state] = captures(c)?;
    Ok(PullQueue::at(state, Flow::Property))
}

pub(crate) fn iterator_line(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let line = arg(c, args, 0);
    queue(c)?.push(c, line)?;
    Ok(c.undefined())
}

pub(crate) fn iterator_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let error = arg(c, args, 0);
    queue(c)?.fail(c, error)?;
    Ok(c.undefined())
}

pub(crate) fn iterator_close(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    queue(c)?.close(c)?;
    Ok(c.undefined())
}

/// `next()`: a buffered line, the pending error, the end, or a promise of the next line.
pub(crate) fn iterator_next(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    queue(c)?.next(c)
}

/// `return()`.
pub(crate) fn iterator_return(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    queue(c)?.close(c)
}

/// `throw(err)`.
pub(crate) fn iterator_throw(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let error = arg(c, args, 0);
    if !c.is_error_rooted(error)? {
        return Err(invalid_type(
            c,
            error,
            "EventEmitter.AsyncIterator",
            "an instance of Error",
        ));
    }
    queue(c)?.fail(c, error)?;
    Ok(c.undefined())
}
