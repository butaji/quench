//! Writes through a handle's engine: the synchronous write straight into the caller's views,
//! and the asynchronous write on a native worker whose completion `poll` delivers.
use super::*;
use crate::modules::zlib_native_codec::Step;
use std::ops::Range;
use std::sync::mpsc::{self, TryRecvError};

struct Write {
    flush: i32,
    /// The input view and the range of it to compress, validated; `None` for an empty null.
    input: Option<(RootId, Range<usize>)>,
    delivery: Delivery,
}

struct Delivery {
    target: RootId,
    offset: usize,
    capacity: usize,
    input_length: usize,
}

/// A worker's finished write: the engine it used, its result and the output it produced.
pub(super) struct Completed {
    engine: Engine,
    result: Result<Step, Failure>,
    output: Vec<u8>,
}

/// Argument slots of a write call: the flush mode and the input view come first, then the
/// input's offset and length, the output view and the output's offset and capacity.
const INPUT_OFFSET_ARG: usize = 2;
const INPUT_LENGTH_ARG: usize = 3;
const OUTPUT_ARG: usize = 4;
const OUTPUT_OFFSET_ARG: usize = 5;
const OUTPUT_CAPACITY_ARG: usize = 6;

fn arguments(c: &mut Context<'_>, args: &[RootId]) -> Result<Write, RootedError> {
    let flush = number(c, args, 0)? as i32;
    let input = *args
        .get(1)
        .ok_or_else(|| RootedError::host("compression input missing"))?;
    let begin = number(c, args, INPUT_OFFSET_ARG)?;
    let length = number(c, args, INPUT_LENGTH_ARG)?;
    let range = begin
        ..begin
            .checked_add(length)
            .ok_or_else(|| fail(c, "Compression input range overflow"))?;
    let input = input_view(c, input, length, range)?;
    let delivery = output_delivery(c, args, length)?;
    Ok(Write {
        flush,
        input,
        delivery,
    })
}

/// The input view and its range, checked against the view's length; `None` for an empty null.
fn input_view(
    c: &mut Context<'_>,
    input: RootId,
    length: usize,
    range: Range<usize>,
) -> Result<Option<(RootId, Range<usize>)>, RootedError> {
    // Not copied: a synchronous write reads the view, often a whole file's bytes, in place.
    if c.rooted_value(input).is_some_and(|v| v.is_null()) && length == 0 {
        Ok(None)
    } else if c
        .with_view_bytes_rooted(input, |bytes| range.end <= bytes.len())
        .ok_or_else(|| fail(c, "Compression input is not a buffer view"))?
    {
        Ok(Some((input, range)))
    } else {
        Err(fail(c, "Compression input range out of bounds"))
    }
}

/// The output view and the range of it a write delivers into, checked against the view's length.
fn output_delivery(
    c: &mut Context<'_>,
    args: &[RootId],
    length: usize,
) -> Result<Delivery, RootedError> {
    let output = *args
        .get(OUTPUT_ARG)
        .ok_or_else(|| RootedError::host("compression output missing"))?;
    let offset = number(c, args, OUTPUT_OFFSET_ARG)?;
    let capacity = number(c, args, OUTPUT_CAPACITY_ARG)?;
    let output_length = c
        .with_view_bytes_rooted(output, <[u8]>::len)
        .ok_or_else(|| fail(c, "Compression output is not a buffer view"))?;
    if offset
        .checked_add(capacity)
        .is_none_or(|end| end > output_length)
    {
        return Err(fail(c, "Compression output range out of bounds"));
    }
    Ok(Delivery {
        target: output,
        offset,
        capacity,
        input_length: length,
    })
}

/// A worker's own copy of the input range, which the guest may change while it runs.
fn input_copy(c: &Context<'_>, input: Option<&(RootId, Range<usize>)>) -> Vec<u8> {
    input
        .and_then(|(view, range)| {
            c.with_view_bytes_rooted(*view, |bytes| bytes.get(range.clone()).map(<[u8]>::to_vec))?
        })
        .unwrap_or_default()
}

/// Takes entry `i`'s ready engine out of its slot for the duration of a write; a handle that
/// is not ready keeps its phase.
fn take_ready(c: &mut Context<'_>, i: usize) -> Result<Engine, RootedError> {
    let shared = node_state(c);
    let phase = std::mem::replace(
        &mut shared.borrow_mut().native.zlib.entries[i].phase,
        Phase::New,
    );
    match phase {
        Phase::Ready(engine) => Ok(engine),
        other => {
            shared.borrow_mut().native.zlib.entries[i].phase = other;
            Err(fail(c, "Compression handle is not ready"))
        }
    }
}

/// Hands `engine` back to entry `i` as ready; returns whether a close was requested meanwhile.
fn restore_ready(c: &mut Context<'_>, i: usize, engine: Engine) -> bool {
    let shared = node_state(c);
    let mut state = shared.borrow_mut();
    let entry = &mut state.native.zlib.entries[i];
    entry.phase = Phase::Ready(engine);
    entry.close_requested
}

/// Runs `engine` over the input and output views in place; `None` when a view is gone.
fn write_views(
    c: &mut Context<'_>,
    engine: &mut Engine,
    flush: i32,
    input: Option<&(RootId, Range<usize>)>,
    delivery: &Delivery,
) -> Option<Option<Result<Step, Failure>>> {
    let range = delivery.offset..delivery.offset + delivery.capacity;
    let mut step = |from: &[u8], bytes: &mut [u8]| {
        bytes
            .get_mut(range.clone())
            .map(|to| engine.write(flush, from, to))
    };
    match input {
        Some((view, within)) => {
            c.with_view_and_buffer_bytes_mut_rooted(*view, within.clone(), delivery.target, step)
        }
        None => c.with_buffer_bytes_mut_rooted(delivery.target, |bytes| step(&[], bytes)),
    }
}

pub(crate) fn write_sync(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let i = index(c, handle)?;
    let write = arguments(c, args)?;
    let api = c.host_function_data()?;
    let mut engine = take_ready(c, i)?;
    // The engine writes into the output view itself, as Node's does.
    let result = write_views(
        c,
        &mut engine,
        write.flush,
        write.input.as_ref(),
        &write.delivery,
    );
    // Restore the real engine before any guest callback can close or re-enter it.
    restore_ready(c, i, engine);
    let result = result
        .flatten()
        .ok_or_else(|| fail(c, "Compression output is not writable"))?;
    complete(c, api, handle, write.delivery, &result, None, false)?;
    Ok(c.undefined())
}

/// Copies the first `produced` bytes of a worker's `output` into the delivery's target view.
fn copy_output(
    c: &mut Context<'_>,
    delivery: &Delivery,
    produced: usize,
    output: &[u8],
) -> Result<(), RootedError> {
    let range = delivery.offset..delivery.offset + produced;
    c.with_buffer_bytes_mut_rooted(delivery.target, |bytes| {
        bytes
            .get_mut(range)
            .map(|to| to.copy_from_slice(&output[..produced]))
    })
    .flatten()
    .ok_or_else(|| fail(c, "Compression output is not writable"))?;
    Ok(())
}

/// Publishes a step's progress on the write state: the output space left and the input
/// left unread.
fn record_progress(
    c: &mut Context<'_>,
    data: RootId,
    delivery: &Delivery,
    step: &Step,
) -> Result<(), RootedError> {
    let state = get(c, data, "state")?;
    for (name, n) in [
        ("0", delivery.capacity - step.produced),
        ("1", delivery.input_length - step.consumed),
    ] {
        let n = c.number(n as f64);
        let k = c.string_rooted(name);
        c.set_property_rooted(state, k, n, state)?;
    }
    Ok(())
}

fn complete(
    c: &mut Context<'_>,
    api: RootId,
    handle: RootId,
    delivery: Delivery,
    result: &Result<Step, Failure>,
    output: Option<&[u8]>,
    asynchronous: bool,
) -> Result<(), RootedError> {
    let data = payload(c, api, handle)?;
    match result {
        Ok(step) => {
            // A worker's output is copied in; a synchronous write wrote in place.
            if let Some(output) = output {
                copy_output(c, &delivery, step.produced, output)?;
            }
            record_progress(c, data, &delivery, step)?;
            if asynchronous {
                let callback = get(c, data, "callback")?;
                c.call_rooted(callback, handle, &[])?;
            }
        }
        Err(error) => emit_error(c, handle, error)?,
    }
    Ok(())
}

/// Runs `engine` on a native worker over `input`; the completion arrives on the returned channel.
fn submit_write(
    mut engine: Engine,
    flush: i32,
    input: Vec<u8>,
    capacity: usize,
) -> Result<mpsc::Receiver<Completed>, RootedError> {
    let (tx, rx) = mpsc::channel();
    crate::modules::native_work::submit(move || {
        let mut output = vec![0; capacity];
        let result = engine.write(flush, &input, &mut output);
        let _ = tx.send(Completed {
            engine,
            result,
            output,
        });
    })
    .map_err(RootedError::host)?;
    Ok(rx)
}

/// Queues the poll that delivers a submitted write, carrying the write's arguments with it.
fn queue_write_poll(
    c: &mut Context<'_>,
    api: RootId,
    handle: RootId,
    args: &[RootId],
    write: &Write,
) -> Result<(), RootedError> {
    let input = *args
        .get(1)
        .ok_or_else(|| RootedError::host("compression input missing"))?;
    let offset = c.number(write.delivery.offset as f64);
    let capacity = c.number(write.delivery.capacity as f64);
    let length = number(c, args, INPUT_LENGTH_ARG)?;
    let length = c.number(length as f64);
    let data = c.array_rooted(&[
        api,
        handle,
        input,
        write.delivery.target,
        offset,
        capacity,
        length,
    ])?;
    queue_poll(c, data)
}

fn queue_poll(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let callback =
        c.host_function_with_data(crate::host::shared_vm::operation!("zlibNativePoll"), data)?;
    let shared = node_state(c);
    let id = shared
        .borrow_mut()
        .scheduler
        .reserve_shared_immediate_id()
        .ok_or_else(|| RootedError::host("compression completion identifiers exhausted"))?;
    let callback = c.retain(callback)?;
    let undefined = c.undefined();
    let receiver = c.retain(undefined)?;
    shared.borrow_mut().scheduler.queue_shared_immediate(
        id,
        crate::modules::shared_event_loop::SharedImmediateOwner::Worker,
        crate::modules::shared_event_loop::SharedCallback {
            execution: None,
            callback,
            receiver,
            args: Vec::new(),
        },
    );
    Ok(())
}

pub(crate) fn write(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let i = index(c, handle)?;
    let write = arguments(c, args)?;
    let api = c.host_function_data()?;
    let engine = take_ready(c, i)?;
    let input = input_copy(c, write.input.as_ref());
    let receiver = submit_write(engine, write.flush, input, write.delivery.capacity)?;
    node_state(c).borrow_mut().native.zlib.entries[i].phase = Phase::Busy(receiver);
    queue_write_poll(c, api, handle, args, &write)?;
    Ok(c.undefined())
}

/// The worker's completion of entry `i`, once it has finished; `None` while it still runs.
fn receive_completion(c: &mut Context<'_>, i: usize) -> Result<Option<Completed>, RootedError> {
    let shared = node_state(c);
    let state = shared.borrow();
    let received = match &state.native.zlib.entries[i].phase {
        Phase::Busy(rx) => rx.try_recv(),
        _ => {
            return Err(RootedError::host(
                "compression completion has no pending work",
            ));
        }
    };
    match received {
        Ok(completed) => Ok(Some(completed)),
        Err(TryRecvError::Empty) => Ok(None),
        Err(TryRecvError::Disconnected) => Err(RootedError::host(
            "compression worker terminated without a result",
        )),
    }
}

/// The delivery of a completed write, from the target, offset, capacity and length the poll
/// data carries.
fn completion_delivery(c: &mut Context<'_>, data: RootId) -> Result<Delivery, RootedError> {
    let target = get(c, data, "3")?;
    let offset = get(c, data, "4")?;
    let offset = c.to_number(offset)? as usize;
    let capacity = get(c, data, "5")?;
    let capacity = c.to_number(capacity)? as usize;
    let length = get(c, data, "6")?;
    let length = c.to_number(length)? as usize;
    Ok(Delivery {
        target,
        offset,
        capacity,
        input_length: length,
    })
}

pub(crate) fn poll(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let api = get(c, data, "0")?;
    let handle = get(c, data, "1")?;
    let i = index(c, handle)?;
    let Some(completed) = receive_completion(c, i)? else {
        queue_poll(c, data)?;
        return Ok(c.undefined());
    };
    let Completed {
        engine,
        result,
        output,
    } = completed;
    let close_requested = restore_ready(c, i, engine);
    let delivery = completion_delivery(c, data)?;
    complete(c, api, handle, delivery, &result, Some(&output), true)?;
    if close_requested {
        close_handle(c, api, handle)?;
    }
    Ok(c.undefined())
}
