//! The queue of values: a record heading a singly linked list of `{ value, next }` cells.

use super::{num, put_num, record};
use crate::modules::js::{Context, Done, Outcome, get, is_undefined, put};
use quench_runtime::{RootId, RootedError};

const HEAD: &str = "head";
const TAIL: &str = "tail";
use crate::modules::keys::NEXT;
use crate::modules::keys::VALUE;
use quench_runtime::property_names::LENGTH;

pub(crate) fn new(c: &mut Context<'_>) -> Outcome {
    let empty = c.number(0.0);
    record(c, &[LENGTH], &[empty])
}

pub(crate) fn len(c: &mut Context<'_>, list: RootId) -> Result<usize, RootedError> {
    Ok(num(c, list, LENGTH)? as usize)
}

pub(crate) fn push(c: &mut Context<'_>, list: RootId, value: RootId) -> Done {
    let cell = record(c, &[VALUE], &[value])?;
    let tail = get(c, list, TAIL)?;
    if is_undefined(c, tail) {
        put(c, list, HEAD, cell)?;
    } else {
        put(c, tail, NEXT, cell)?;
    }
    put(c, list, TAIL, cell)?;
    let length = len(c, list)?;
    put_num(c, list, LENGTH, (length + 1) as f64)
}

/// The first value; the list must not be empty.
pub(crate) fn peek(c: &mut Context<'_>, list: RootId) -> Outcome {
    let head = get(c, list, HEAD)?;
    get(c, head, VALUE)
}

/// Removes and returns the first value; the list must not be empty.
pub(crate) fn shift(c: &mut Context<'_>, list: RootId) -> Outcome {
    let head = get(c, list, HEAD)?;
    let value = get(c, head, VALUE)?;
    let next = get(c, head, NEXT)?;
    put(c, list, HEAD, next)?;
    if is_undefined(c, next) {
        let undefined = c.undefined();
        put(c, list, TAIL, undefined)?;
    }
    let length = len(c, list)?;
    put_num(c, list, LENGTH, (length - 1) as f64)?;
    Ok(value)
}

/// Every value, in order, leaving the list empty.
pub(crate) fn drain(c: &mut Context<'_>, list: RootId) -> Result<Vec<RootId>, RootedError> {
    let mut values = Vec::with_capacity(len(c, list)?);
    let mut cell = get(c, list, HEAD)?;
    while !is_undefined(c, cell) {
        values.push(get(c, cell, VALUE)?);
        cell = get(c, cell, NEXT)?;
    }
    let undefined = c.undefined();
    put(c, list, HEAD, undefined)?;
    put(c, list, TAIL, undefined)?;
    put_num(c, list, LENGTH, 0.0)?;
    Ok(values)
}
