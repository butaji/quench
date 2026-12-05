//! The async iterator over an interface's lines (`rl[Symbol.asyncIterator]()`).

use super::slot::Slot;
use super::{ITERATOR_HIGH_WATER_MARK, invalid_type};
use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, closure, get, get_slot, is_undefined, put,
    put_slot,
};
use crate::modules::stream_shared_vm::{number, on, remove_listener, truthy_member};
use quench_runtime::{RootId, RootedError};

/// The iterator's state, as the captures of its methods and listeners.
#[derive(Clone, Copy)]
enum IteratorField {
    Interface,
    Lines,
    Waiting,
    Error,
    Finished,
    Listeners,
}

const ITERATOR_FIELDS: usize = 6;

fn iterator_state(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let [state] = captures(c)?;
    Ok(state)
}

fn field(c: &mut Context<'_>, state: RootId, which: IteratorField) -> Outcome {
    get(c, state, &(which as usize).to_string())
}

fn set_field(
    c: &mut Context<'_>,
    state: RootId,
    which: IteratorField,
    value: RootId,
) -> Result<(), RootedError> {
    put(c, state, &(which as usize).to_string(), value)
}

/// `rl[Symbol.asyncIterator]()`: one iterator per interface.
pub(crate) fn async_iterator(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let existing = get_slot(c, this, Slot::LineObjectStream)?;
    if !is_undefined(c, existing) {
        return Ok(existing);
    }
    let state = iterator_state_for(c, this)?;
    let iterator = iterator_object(c, state)?;
    put_slot(c, this, Slot::LineObjectStream, iterator)?;
    Ok(iterator)
}

/// A new iterator's state, listening on `this` for its lines, errors and close.
fn iterator_state_for(c: &mut Context<'_>, this: RootId) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let state = c.array_rooted(&[undefined; ITERATOR_FIELDS])?;
    set_field(c, state, IteratorField::Interface, this)?;
    let lines = c.array_rooted(&[])?;
    set_field(c, state, IteratorField::Lines, lines)?;
    let waiting = c.array_rooted(&[])?;
    set_field(c, state, IteratorField::Waiting, waiting)?;
    let no = c.boolean(false);
    set_field(c, state, IteratorField::Finished, no)?;
    let on_line = closure(
        c,
        crate::host::shared_vm::operation!("readlineIteratorLine"),
        "eventHandler",
        &[state],
    )?;
    let on_error = closure(
        c,
        crate::host::shared_vm::operation!("readlineIteratorError"),
        "errorHandler",
        &[state],
    )?;
    let on_close = closure(
        c,
        crate::host::shared_vm::operation!("readlineIteratorClose"),
        "closeHandler",
        &[state],
    )?;
    let listeners = c.array_rooted(&[on_line, on_error, on_close])?;
    set_field(c, state, IteratorField::Listeners, listeners)?;
    on(c, this, "line", on_line)?;
    on(c, this, "error", on_error)?;
    on(c, this, "close", on_close)?;
    Ok(state)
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

fn settled(c: &mut Context<'_>, value: RootId, done: bool) -> Outcome {
    let result = crate::modules::stream_shared_vm::iterator_result(c, value, done)?;
    let promise = c.pending_promise_rooted()?;
    c.resolve_promise_rooted(promise, result)?;
    Ok(promise)
}

fn rejected(c: &mut Context<'_>, error: RootId) -> Outcome {
    let promise = c.pending_promise_rooted()?;
    c.reject_promise_rooted(promise, error)?;
    Ok(promise)
}

pub(crate) fn iterator_line(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let state = iterator_state(c)?;
    let line = arg(c, args, 0);
    let waiting = field(c, state, IteratorField::Waiting)?;
    if number(c, waiting, "length")? > 0.0 {
        let promise = call_method(c, waiting, "shift", &[])?;
        let result = crate::modules::stream_shared_vm::iterator_result(c, line, false)?;
        c.resolve_promise_rooted(promise, result)?;
    } else {
        let lines = field(c, state, IteratorField::Lines)?;
        call_method(c, lines, "push", &[line])?;
        if number(c, lines, "length")? > ITERATOR_HIGH_WATER_MARK {
            let interface = field(c, state, IteratorField::Interface)?;
            call_method(c, interface, "pause", &[])?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn iterator_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let state = iterator_state(c)?;
    let error = arg(c, args, 0);
    let waiting = field(c, state, IteratorField::Waiting)?;
    if number(c, waiting, "length")? > 0.0 {
        let promise = call_method(c, waiting, "shift", &[])?;
        c.reject_promise_rooted(promise, error)?;
    } else {
        set_field(c, state, IteratorField::Error, error)?;
    }
    finish_iterator(c, state)?;
    Ok(c.undefined())
}

pub(crate) fn iterator_close(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let state = iterator_state(c)?;
    finish_iterator(c, state)?;
    Ok(c.undefined())
}

/// Stop listening, and end every waiting `next()`.
fn finish_iterator(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let yes = c.boolean(true);
    set_field(c, state, IteratorField::Finished, yes)?;
    let interface = field(c, state, IteratorField::Interface)?;
    let listeners = field(c, state, IteratorField::Listeners)?;
    let listeners = c.array_like_values_rooted(listeners)?;
    for (event, listener) in ["line", "error", "close"].into_iter().zip(listeners) {
        remove_listener(c, interface, event, listener)?;
    }
    let waiting = field(c, state, IteratorField::Waiting)?;
    let undefined = c.undefined();
    for promise in c.array_like_values_rooted(waiting)? {
        let result = crate::modules::stream_shared_vm::iterator_result(c, undefined, true)?;
        c.resolve_promise_rooted(promise, result)?;
    }
    let empty = c.array_rooted(&[])?;
    set_field(c, state, IteratorField::Waiting, empty)
}

/// `next()`: a buffered line, the pending error, the end, or a promise of the next line.
pub(crate) fn iterator_next(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let state = iterator_state(c)?;
    let lines = field(c, state, IteratorField::Lines)?;
    if number(c, lines, "length")? > 0.0 {
        let line = call_method(c, lines, "shift", &[])?;
        let interface = field(c, state, IteratorField::Interface)?;
        if truthy_member(c, interface, "paused")?
            && number(c, lines, "length")? < ITERATOR_HIGH_WATER_MARK
        {
            call_method(c, interface, "resume", &[])?;
        }
        return settled(c, line, false);
    }
    let error = field(c, state, IteratorField::Error)?;
    if !is_undefined(c, error) {
        let undefined = c.undefined();
        set_field(c, state, IteratorField::Error, undefined)?;
        return rejected(c, error);
    }
    let finished = field(c, state, IteratorField::Finished)?;
    if c.truthy_rooted(finished)? {
        let undefined = c.undefined();
        return settled(c, undefined, true);
    }
    let promise = c.pending_promise_rooted()?;
    let waiting = field(c, state, IteratorField::Waiting)?;
    call_method(c, waiting, "push", &[promise])?;
    Ok(promise)
}

/// `return()`.
pub(crate) fn iterator_return(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let state = iterator_state(c)?;
    finish_iterator(c, state)?;
    let undefined = c.undefined();
    settled(c, undefined, true)
}

/// `throw(err)`.
pub(crate) fn iterator_throw(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let state = iterator_state(c)?;
    let error = arg(c, args, 0);
    if !c.is_error_rooted(error)? {
        return Err(invalid_type(
            c,
            error,
            "EventEmitter.AsyncIterator",
            "an instance of Error",
        ));
    }
    set_field(c, state, IteratorField::Error, error)?;
    let interface = field(c, state, IteratorField::Interface)?;
    let listeners = field(c, state, IteratorField::Listeners)?;
    let listeners = c.array_like_values_rooted(listeners)?;
    for (event, listener) in ["line", "error", "close"].into_iter().zip(listeners) {
        remove_listener(c, interface, event, listener)?;
    }
    let yes = c.boolean(true);
    set_field(c, state, IteratorField::Finished, yes)?;
    Ok(c.undefined())
}
