//! Chunk processing: the synchronous and asynchronous handle writes and their completion callbacks.

use crate::modules::js::{
    arg, call_method, captures, closure, get, is_nullish, put, set_capture, Context, Outcome,
};
use crate::modules::stream_shared_vm::{next_tick, number, put_number};
use quench_runtime::{RootId, RootedError};

use super::buffers::{allocate, buffer_too_large, concat, slice};
use super::validation::plain_error;
use super::{Internal, internal};

pub(super) fn byte_length(c: &mut Context<'_>, chunk: RootId) -> Result<f64, RootedError> {
    number(c, chunk, "byteLength")
}

/// `_close(engine)`: close the handle once; a closed engine has none.
pub(super) fn close_handle(c: &mut Context<'_>, engine: RootId) -> Result<(), RootedError> {
    let handle = get(c, engine, "_handle")?;
    if !is_nullish(c, handle) {
        call_method(c, handle, "close", &[])?;
    }
    let null = c.null();
    put(c, engine, "_handle", null)
}

/// `processChunkSync(self, chunk, flushFlag)`: run the handle until it leaves output room,
/// collecting what it wrote.
pub(super) fn process_chunk_sync(
    c: &mut Context<'_>,
    engine: RootId,
    chunk: RootId,
    flush: RootId,
) -> Outcome {
    let mut available_in = byte_length(c, chunk)?;
    let chunk_size = number(c, engine, "_chunkSize")?;
    let mut offset = number(c, engine, "_outOffset")?;
    let mut available_out = chunk_size - offset;
    let mut in_offset = 0.0;
    let mut buffers = Vec::new();
    let mut read = 0.0;
    let mut input_read = 0.0;
    let state = get(c, engine, "_writeState")?;
    let handle = get(c, engine, "_handle")?;
    let mut buffer = get(c, engine, "_outBuffer")?;
    let undefined = c.undefined();
    let seen = c.array_rooted(&[undefined])?;
    let listener = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("zlibSyncOnError"),
        "onError",
        seen,
    )?;
    crate::modules::stream_shared_vm::on(c, engine, "error", listener)?;
    let error_key = internal(c, Internal::Error)?;
    loop {
        let values = [in_offset, available_in, offset, available_out].map(|value| c.number(value));
        call_method(
            c,
            handle,
            "writeSync",
            &[
                flush, chunk, values[0], values[1], buffer, values[2], values[3],
            ],
        )?;
        let error = get(c, seen, "0")?;
        if c.truthy_rooted(error)? {
            return Err(c.throw(error));
        }
        let error = c.get_property_rooted(engine, error_key)?;
        if c.truthy_rooted(error)? {
            return Err(c.throw(error));
        }
        let out_after = number(c, state, "0")?;
        let in_after = number(c, state, "1")?;
        let in_delta = available_in - in_after;
        input_read += in_delta;
        let have = available_out - out_after;
        if have > 0.0 {
            let out = slice(c, buffer, offset, have)?;
            offset += have;
            buffers.push(out);
            read += have;
            let maximum = number(c, engine, "_maxOutputLength")?;
            if read > maximum {
                close_handle(c, engine)?;
                return Err(buffer_too_large(c, maximum));
            }
        }
        if out_after == 0.0 || offset >= chunk_size {
            available_out = chunk_size;
            offset = 0.0;
            buffer = allocate(c, chunk_size)?;
        }
        if out_after != 0.0 {
            break;
        }
        in_offset += in_delta;
        available_in = in_after;
    }
    put_number(c, engine, "bytesWritten", input_read)?;
    close_handle(c, engine)?;
    concat(c, &buffers, read)
}

/// The listener `processChunkSync` keeps for the error it reports.
pub(crate) fn sync_on_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let error = arg(c, args, 0);
    set_capture(c, 0, error)?;
    Ok(c.undefined())
}

/// `processChunk(self, chunk, flushFlag, cb)`: start an asynchronous write; the handle
/// calls `processCallback` when it completes.
pub(super) fn process_chunk(
    c: &mut Context<'_>,
    engine: RootId,
    chunk: RootId,
    flush: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let handle = get(c, engine, "_handle")?;
    if !c.truthy_rooted(handle)? {
        return next_tick(c, callback, &[]);
    }
    let chunk_size = number(c, engine, "_chunkSize")?;
    let offset = number(c, engine, "_outOffset")?;
    let available_in = byte_length(c, chunk)?;
    put(c, handle, "buffer", chunk)?;
    put(c, handle, "cb", callback)?;
    put_number(c, handle, "availOutBefore", chunk_size - offset)?;
    put_number(c, handle, "availInBefore", available_in)?;
    put_number(c, handle, "inOff", 0.0)?;
    put(c, handle, "flushFlag", flush)?;
    let buffer = get(c, engine, "_outBuffer")?;
    let values = [0.0, available_in, offset, chunk_size - offset].map(|value| c.number(value));
    call_method(
        c,
        handle,
        "write",
        &[
            flush, chunk, values[0], values[1], buffer, values[2], values[3],
        ],
    )?;
    Ok(())
}

/// `handle.write(...)` for the input the handle has left, into the stream's output window.
pub(super) fn continue_write(c: &mut Context<'_>, handle: RootId, engine: RootId) -> Result<(), RootedError> {
    let flush = get(c, handle, "flushFlag")?;
    let input = get(c, handle, "buffer")?;
    let in_offset = get(c, handle, "inOff")?;
    let available_in = get(c, handle, "availInBefore")?;
    let buffer = get(c, engine, "_outBuffer")?;
    let offset = get(c, engine, "_outOffset")?;
    let chunk_size = get(c, engine, "_chunkSize")?;
    call_method(
        c,
        handle,
        "write",
        &[
            flush,
            input,
            in_offset,
            available_in,
            buffer,
            offset,
            chunk_size,
        ],
    )?;
    Ok(())
}

pub(super) fn finish_handle_callback(c: &mut Context<'_>, handle: RootId, args: &[RootId]) -> Outcome {
    call_method(c, handle, "cb", args)?;
    Ok(c.undefined())
}

/// `processCallback()`, called by the handle (`this`) when a write completes.
pub(crate) fn process_callback(c: &mut Context<'_>, handle: RootId, _: &[RootId]) -> Outcome {
    let owner = crate::modules::net_reference_shared_vm::owner_symbol(c)?;
    let engine = c.get_property_rooted(handle, owner)?;
    let state = get(c, engine, "_writeState")?;
    let null = c.null();
    if crate::modules::stream_shared_vm::truthy_member(c, engine, "destroyed")? {
        put(c, handle, "buffer", null)?;
        return finish_handle_callback(c, handle, &[]);
    }
    let out_after = number(c, state, "0")?;
    let in_after = number(c, state, "1")?;
    let in_delta = number(c, handle, "availInBefore")? - in_after;
    let written = number(c, engine, "bytesWritten")?;
    put_number(c, engine, "bytesWritten", written + in_delta)?;
    let have = number(c, handle, "availOutBefore")? - out_after;
    let mut full = false;
    if have > 0.0 {
        let buffer = get(c, engine, "_outBuffer")?;
        let offset = number(c, engine, "_outOffset")?;
        let out = slice(c, buffer, offset, have)?;
        put_number(c, engine, "_outOffset", offset + have)?;
        let pushed = call_method(c, engine, "push", &[out])?;
        full = !c.truthy_rooted(pushed)?;
    }
    if crate::modules::stream_shared_vm::truthy_member(c, engine, "destroyed")? {
        return finish_handle_callback(c, handle, &[]);
    }
    let chunk_size = number(c, engine, "_chunkSize")?;
    if out_after == 0.0 || number(c, engine, "_outOffset")? >= chunk_size {
        put_number(c, handle, "availOutBefore", chunk_size)?;
        put_number(c, engine, "_outOffset", 0.0)?;
        let buffer = allocate(c, chunk_size)?;
        put(c, engine, "_outBuffer", buffer)?;
    }
    if out_after == 0.0 {
        let in_offset = number(c, handle, "inOff")?;
        put_number(c, handle, "inOff", in_offset + in_delta)?;
        put_number(c, handle, "availInBefore", in_after)?;
        if full {
            let old_read = get(c, engine, "_read")?;
            let resume = closure(
                c,
                crate::host::shared_vm::operation!("zlibResumeOnRead"),
                "",
                &[engine, handle, old_read],
            )?;
            put(c, engine, "_read", resume)?;
        } else {
            continue_write(c, handle, engine)?;
        }
        return Ok(c.undefined());
    }
    if in_after > 0.0 {
        if crate::modules::stream_shared_vm::truthy_member(c, engine, "_rejectGarbageAfterEnd")? {
            let error = plain_error(
                c,
                "Trailing junk found after the end of the compressed stream",
                crate::modules::codes::TRAILING_JUNK_AFTER_STREAM_END,
            )?;
            call_method(c, engine, "destroy", &[error])?;
            return finish_handle_callback(c, handle, &[error]);
        }
        call_method(c, engine, "push", &[null])?;
    }
    put(c, handle, "buffer", null)?;
    finish_handle_callback(c, handle, &[])
}

/// The `_read` a full readable buffer leaves in place: restore the original, continue the
/// write, then read.
pub(crate) fn resume_on_read(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [engine, handle, old_read] = captures(c)?;
    put(c, engine, "_read", old_read)?;
    continue_write(c, handle, engine)?;
    let size = arg(c, args, 0);
    call_method(c, engine, "_read", &[size])
}

/// `zlibOnError(message, errno, code)`, called by the handle (`this`).
pub(crate) fn on_error(c: &mut Context<'_>, handle: RootId, args: &[RootId]) -> Outcome {
    let (message, errno, code) = (arg(c, args, 0), arg(c, args, 1), arg(c, args, 2));
    let owner = crate::modules::net_reference_shared_vm::owner_symbol(c)?;
    let engine = c.get_property_rooted(handle, owner)?;
    let message = c.to_string(message)?;
    let error = c.error_rooted(&message)?;
    put(c, error, "errno", errno)?;
    put(c, error, "code", code)?;
    call_method(c, engine, "destroy", &[error])?;
    let key = internal(c, Internal::Error)?;
    c.set_property_rooted(engine, key, error, engine)?;
    Ok(c.undefined())
}
