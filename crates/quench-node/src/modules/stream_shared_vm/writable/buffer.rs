//! Buffered writes: the requests a busy `Writable` queues, their hand-off to `_writev` or to
//! `_write` one at a time, and the failure of what is still queued when the stream is destroyed.

use super::finish::call_finished_callbacks;
use super::*;
use crate::host::shared_vm::operation;

/// Consumed buffered writes a state keeps before compacting its front.
const BUFFER_COMPACTION_INDEX: f64 = 256.0;

/// `state.writecb = cb` unless it is `nop`.
fn hold_callback(c: &mut Context<'_>, state: RootId, callback: RootId) -> Result<(), RootedError> {
    let nop = intrinsic(c, |i| i.nop)?;
    if !c.strict_equal_rooted(callback, nop)? {
        put_slot(c, state, Slot::WriteCbValue, callback)?;
        change(c, state, WRITE_CB, 0)?;
    }
    Ok(())
}

/// Queues one write request behind the writes in flight, or behind a corked stream.
fn buffer_request(
    c: &mut Context<'_>,
    state: RootId,
    field: u32,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if field & BUFFERED == 0 {
        change(c, state, BUFFERED, 0)?;
        let list = c.array_rooted(&[])?;
        put_slot(c, state, Slot::BufferedValue, list)?;
    }
    let request = c.object_rooted()?;
    put(c, request, "chunk", chunk)?;
    put(c, request, "encoding", encoding)?;
    put(c, request, "callback", callback)?;
    let list = get_slot(c, state, Slot::BufferedValue)?;
    call_method(c, list, "push", &[request])?;
    let all_buffers = c
        .string_text(encoding)?
        .is_some_and(|name| name == "buffer");
    if bits(c, state)? & ALL_BUFFERS != 0 && !all_buffers {
        change(c, state, 0, ALL_BUFFERS)?;
    }
    let nop = intrinsic(c, |i| i.nop)?;
    if bits(c, state)? & ALL_NOOP != 0 && !c.strict_equal_rooted(callback, nop)? {
        change(c, state, 0, ALL_NOOP)?;
    }
    Ok(())
}

/// Hands one chunk straight to `_write`, its callback held until that write completes.
fn write_through(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    size: f64,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    put_number(c, state, "writelen", size)?;
    hold_callback(c, state, callback)?;
    change(c, state, WRITING | SYNC | EXPECT_WRITE_CB, 0)?;
    let onwrite = get(c, state, "onwrite")?;
    call_method(c, stream, "_write", &[chunk, encoding, onwrite])?;
    change(c, state, 0, SYNC)?;
    Ok(())
}

/// `writeOrBuffer(stream, state, chunk, encoding, callback)`.
pub(super) fn write_or_buffer(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<bool, RootedError> {
    let size = state::chunk_size(c, state, chunk)?;
    let length = number(c, state, "length")? + size;
    put_number(c, state, "length", length)?;
    let field = bits(c, state)?;
    if field & (WRITING | state::ERRORED | CORKED | state::CONSTRUCTED) != state::CONSTRUCTED {
        buffer_request(c, state, field, chunk, encoding, callback)?;
    } else {
        write_through(c, stream, state, size, chunk, encoding, callback)?;
    }
    let length = number(c, state, "length")?;
    let more = length < number(c, state, "highWaterMark")? || length == 0.0;
    if !more {
        change(c, state, NEED_DRAIN, 0)?;
    }
    Ok(more && bits(c, state)? & (state::DESTROYED | state::ERRORED) == 0)
}

/// `doWrite(stream, state, writev, len, chunk, encoding, cb)`.
fn do_write(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    vectored: bool,
    size: f64,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    put_number(c, state, "writelen", size)?;
    hold_callback(c, state, callback)?;
    let field = change(c, state, WRITING | SYNC | EXPECT_WRITE_CB, 0)?;
    let onwrite = get(c, state, "onwrite")?;
    if field & state::DESTROYED != 0 {
        let error = errors::create(c, StreamError::Destroyed("write"))?;
        let undefined = c.undefined();
        c.call_rooted(onwrite, undefined, &[error])?;
    } else if vectored {
        call_method(c, stream, "_writev", &[chunk, onwrite])?;
    } else {
        call_method(c, stream, "_write", &[chunk, encoding, onwrite])?;
    }
    change(c, state, 0, SYNC)?;
    Ok(())
}

pub(crate) fn error_buffer_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let state = arg(c, args, 0);
    error_buffer(c, state)?;
    Ok(c.undefined())
}

/// The error a destroyed stream's pending callbacks receive.
fn destroyed_error(c: &mut Context<'_>, state: RootId, operation: &str) -> Outcome {
    let errored = get(c, state, "errored")?;
    if is_nullish(c, errored) {
        errors::create(c, StreamError::Destroyed(operation))
    } else {
        Ok(errored)
    }
}

/// `errorBuffer(state)`: fail every buffered write and pending `end` callback.
pub(super) fn error_buffer(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    if state::has(c, state, WRITING)? {
        return Ok(());
    }
    if state::has(c, state, BUFFERED)? {
        let mut index = number(c, state, "bufferedIndex")?;
        loop {
            let buffered = get(c, state, "buffered")?;
            if index >= number(c, buffered, "length")? {
                break;
            }
            let list = get_slot(c, state, Slot::BufferedValue)?;
            let request = get(c, list, &(index as u64).to_string())?;
            let chunk = get(c, request, "chunk")?;
            let callback = get(c, request, "callback")?;
            let size = state::chunk_size(c, state, chunk)?;
            let length = number(c, state, "length")?;
            put_number(c, state, "length", length - size)?;
            let error = destroyed_error(c, state, "write")?;
            let undefined = c.undefined();
            c.call_rooted(callback, undefined, &[error])?;
            index += 1.0;
        }
    }
    let error = destroyed_error(c, state, "end")?;
    call_finished_callbacks(c, state, error)?;
    reset_buffer(c, state)
}

/// Writes the buffered requests in one `_writev` call, whose callbacks settle each request.
fn write_buffered_vectored(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    buffered: RootId,
    first: f64,
    count: f64,
) -> Result<(), RootedError> {
    let pending = number(c, state, "pendingcb")?;
    put_number(c, state, "pendingcb", pending - (count - 1.0))?;
    let all_noop = bits(c, state)? & ALL_NOOP != 0;
    let callback = if all_noop {
        intrinsic(c, |i| i.nop)?
    } else {
        let first_root = c.number(first);
        closure(
            c,
            operation!("streamWritevCallback"),
            "",
            &[buffered, first_root],
        )?
    };
    let chunks = if all_noop && first == 0.0 {
        buffered
    } else {
        let start = c.number(first);
        call_method(c, buffered, "slice", &[start])?
    };
    let all_buffers = state::has(c, state, ALL_BUFFERS)?;
    let flag = c.boolean(all_buffers);
    put(c, chunks, "allBuffers", flag)?;
    let length = number(c, state, "length")?;
    let empty = c.string_rooted("");
    do_write(c, stream, state, true, length, chunks, empty, callback)?;
    reset_buffer(c, state)
}

/// Writes the buffered requests one at a time, stopping at the first write still in flight.
fn write_buffered_each(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    buffered: RootId,
    first: f64,
    object_mode: bool,
) -> Result<(), RootedError> {
    let null = c.null();
    let mut index = first;
    loop {
        let request = get(c, buffered, &(index as u64).to_string())?;
        let chunk = get(c, request, "chunk")?;
        let encoding = get(c, request, "encoding")?;
        let callback = get(c, request, "callback")?;
        put(c, buffered, &(index as u64).to_string(), null)?;
        index += 1.0;
        let size = if object_mode {
            1.0
        } else {
            length_of(c, chunk)?
        };
        do_write(c, stream, state, false, size, chunk, encoding, callback)?;
        if index >= number(c, buffered, "length")? || state::has(c, state, WRITING)? {
            break;
        }
    }
    if index == number(c, buffered, "length")? {
        reset_buffer(c, state)
    } else if index > BUFFER_COMPACTION_INDEX {
        let zero = c.number(0.0);
        let consumed = c.number(index);
        call_method(c, buffered, "splice", &[zero, consumed])?;
        put_number(c, state, "bufferedIndex", 0.0)
    } else {
        put_number(c, state, "bufferedIndex", index)
    }
}

/// `clearBuffer(stream, state)`: write out buffered requests, vectored when `_writev` exists.
pub(super) fn clear_buffer(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    let field = bits(c, state)?;
    if field & (state::DESTROYED | BUFFER_PROCESSING | CORKED | BUFFERED | state::CONSTRUCTED)
        != BUFFERED | state::CONSTRUCTED
    {
        return Ok(());
    }
    let buffered = get_slot(c, state, Slot::BufferedValue)?;
    let first = number(c, state, "bufferedIndex")?;
    let count = number(c, buffered, "length")? - first;
    if count == 0.0 {
        return Ok(());
    }
    change(c, state, BUFFER_PROCESSING, 0)?;
    let writev = get(c, stream, "_writev")?;
    if count > 1.0 && c.truthy_rooted(writev)? {
        write_buffered_vectored(c, stream, state, buffered, first, count)?;
    } else {
        let object_mode = field & state::OBJECT_MODE != 0;
        write_buffered_each(c, stream, state, buffered, first, object_mode)?;
    }
    change(c, state, 0, BUFFER_PROCESSING)?;
    Ok(())
}

/// The callback a vectored write of distinct callbacks receives: each request's.
pub(crate) fn writev_callback(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [buffered, first] = captures(c)?;
    let error = arg(c, args, 0);
    let mut index = c.to_number(first)?;
    let undefined = c.undefined();
    while index < number(c, buffered, "length")? {
        let request = get(c, buffered, &(index as u64).to_string())?;
        let callback = get(c, request, "callback")?;
        c.call_rooted(callback, undefined, &[error])?;
        index += 1.0;
    }
    Ok(undefined)
}
