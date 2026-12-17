//! The queue of a default controller, shared by readable and writable streams: the
//! queue of `{ value, size }` entries, its total size and the desired size it implies
//! (`resetQueue`, `enqueueValueWithSize`, `dequeueValue`, `peekQueueValue`).

use super::readable::field::{HIGH_WATER_MARK, QUEUE, QUEUE_SIZE, SIZE, VALUE};
use super::{get, list, num, put, put_num, record, throw, Context, Done, Outcome, WebError};
use quench_runtime::{RootId, RootedError};

/// The desired size of a controller in the readable state: its high water mark less
/// the queue's total size.
pub(crate) fn desired(c: &mut Context<'_>, controller: RootId) -> Result<f64, RootedError> {
    Ok(num(c, controller, HIGH_WATER_MARK)? - num(c, controller, QUEUE_SIZE)?)
}

/// `resetQueue(controller)`.
pub(crate) fn reset_queue(c: &mut Context<'_>, controller: RootId) -> Done {
    let queue = list::new(c)?;
    put(c, controller, QUEUE, queue)?;
    put_num(c, controller, QUEUE_SIZE, 0.0)
}

/// `enqueueValueWithSize(controller, value, size)`.
pub(crate) fn enqueue_with_size(
    c: &mut Context<'_>,
    controller: RootId,
    value: RootId,
    size: RootId,
) -> Done {
    let number = c.to_number(size)?;
    if number.is_nan() || number < 0.0 || number == f64::INFINITY {
        let size = c.number(number);
        return Err(throw(c, WebError::ArgValueRange("size", size)));
    }
    let size = c.number(number);
    let entry = record(c, &[VALUE, SIZE], &[value, size])?;
    let queue = get(c, controller, QUEUE)?;
    list::push(c, queue, entry)?;
    let total = num(c, controller, QUEUE_SIZE)?;
    put_num(c, controller, QUEUE_SIZE, total + number)
}

/// `dequeueValue(controller)`.
pub(crate) fn dequeue(c: &mut Context<'_>, controller: RootId) -> Outcome {
    let queue = get(c, controller, QUEUE)?;
    let entry = list::shift(c, queue)?;
    let size = num(c, entry, SIZE)?;
    let total = num(c, controller, QUEUE_SIZE)?;
    put_num(c, controller, QUEUE_SIZE, (total - size).max(0.0))?;
    get(c, entry, VALUE)
}

pub(crate) fn peek(c: &mut Context<'_>, controller: RootId) -> Outcome {
    let queue = get(c, controller, QUEUE)?;
    let entry = list::peek(c, queue)?;
    get(c, entry, VALUE)
}

pub(crate) fn queue_length(c: &mut Context<'_>, controller: RootId) -> Result<usize, RootedError> {
    let queue = get(c, controller, QUEUE)?;
    list::len(c, queue)
}
