//! Chunk processing: the synchronous and asynchronous handle writes and their completion callbacks.

use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, closure, get, is_nullish, put, set_capture,
};
use crate::modules::stream_shared_vm::{next_tick, number, put_number};
use quench_runtime::{RootId, RootedError};

use super::buffers::{allocate, buffer_too_large, concat, slice};
use super::tables::THIRD_ARGUMENT_INDEX;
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

/// The state of one `processChunk` run: the handle, its write state and the cursor it moves.
struct SyncRun {
    engine: RootId,
    chunk: RootId,
    flush: RootId,
    handle: RootId,
    state: RootId,
    seen: RootId,
    error_key: RootId,
    chunk_size: f64,
    buffer: RootId,
    buffers: Vec<RootId>,
    available_in: f64,
    in_offset: f64,
    offset: f64,
    available_out: f64,
    read: f64,
    input_read: f64,
}

impl SyncRun {
    /// The run's start: the engine's window, with the handle's errors routed to `seen`.
    fn start(
        c: &mut Context<'_>,
        engine: RootId,
        chunk: RootId,
        flush: RootId,
    ) -> Result<Self, RootedError> {
        let available_in = byte_length(c, chunk)?;
        let chunk_size = number(c, engine, "_chunkSize")?;
        let offset = number(c, engine, "_outOffset")?;
        let state = get(c, engine, "_writeState")?;
        let handle = get(c, engine, "_handle")?;
        let buffer = get(c, engine, "_outBuffer")?;
        let seen = listen_for_sync_errors(c, engine)?;
        let error_key = internal(c, Internal::Error)?;
        Ok(Self {
            engine,
            chunk,
            flush,
            handle,
            state,
            seen,
            error_key,
            chunk_size,
            buffer,
            buffers: Vec::new(),
            available_in,
            in_offset: 0.0,
            offset,
            available_out: chunk_size - offset,
            read: 0.0,
            input_read: 0.0,
        })
    }

    /// One `writeSync` over the cursor, then the handle's report: the output and input bytes left.
    fn write_once(&mut self, c: &mut Context<'_>) -> Result<(f64, f64), RootedError> {
        let [in_offset, available_in, offset, available_out] = [
            self.in_offset,
            self.available_in,
            self.offset,
            self.available_out,
        ]
        .map(|value| c.number(value));
        call_method(
            c,
            self.handle,
            "writeSync",
            &[
                self.flush,
                self.chunk,
                in_offset,
                available_in,
                self.buffer,
                offset,
                available_out,
            ],
        )?;
        reported_error(c, self.seen, self.engine, self.error_key)?;
        Ok((number(c, self.state, "0")?, number(c, self.state, "1")?))
    }

    /// One step of the run; `false` once the handle has left output room.
    fn step(&mut self, c: &mut Context<'_>) -> Result<bool, RootedError> {
        let (out_after, in_after) = self.write_once(c)?;
        let in_delta = self.available_in - in_after;
        self.input_read += in_delta;
        let have = self.available_out - out_after;
        if have > 0.0 {
            self.take_output(c, have)?;
        }
        if out_after == 0.0 || self.offset >= self.chunk_size {
            self.available_out = self.chunk_size;
            self.offset = 0.0;
            self.buffer = allocate(c, self.chunk_size)?;
        }
        if out_after != 0.0 {
            return Ok(false);
        }
        self.in_offset += in_delta;
        self.available_in = in_after;
        Ok(true)
    }

    /// Keeps the `have` bytes the handle wrote, failing with the buffer limit once they pass it.
    fn take_output(&mut self, c: &mut Context<'_>, have: f64) -> Result<(), RootedError> {
        self.buffers.push(slice(c, self.buffer, self.offset, have)?);
        self.offset += have;
        self.read += have;
        let maximum = number(c, self.engine, "_maxOutputLength")?;
        if self.read > maximum {
            close_handle(c, self.engine)?;
            return Err(buffer_too_large(c, maximum));
        }
        Ok(())
    }

    /// The run's end: `bytesWritten`, the handle closed, and the output as one Buffer.
    fn finish(self, c: &mut Context<'_>) -> Outcome {
        put_number(c, self.engine, "bytesWritten", self.input_read)?;
        close_handle(c, self.engine)?;
        concat(c, &self.buffers, self.read)
    }
}

/// Routes the handle's synchronous errors into a fresh `seen` slot, read by `reported_error`.
pub(super) fn listen_for_sync_errors(
    c: &mut Context<'_>,
    engine: RootId,
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let seen = c.array_rooted(&[undefined])?;
    let listener = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("zlibSyncOnError"),
        "onError",
        seen,
    )?;
    crate::modules::stream_shared_vm::on(c, engine, "error", listener)?;
    Ok(seen)
}

/// Fails with the error the handle reported to `seen`, or else to the engine's error slot.
pub(super) fn reported_error(
    c: &mut Context<'_>,
    seen: RootId,
    engine: RootId,
    error_key: RootId,
) -> Result<(), RootedError> {
    let error = get(c, seen, "0")?;
    if c.truthy_rooted(error)? {
        return Err(c.throw(error));
    }
    let error = c.get_property_rooted(engine, error_key)?;
    if c.truthy_rooted(error)? {
        return Err(c.throw(error));
    }
    Ok(())
}

/// `processChunkSync(self, chunk, flushFlag)`: run the handle until it leaves output room,
/// collecting what it wrote.
pub(super) fn process_chunk_sync(
    c: &mut Context<'_>,
    engine: RootId,
    chunk: RootId,
    flush: RootId,
) -> Outcome {
    let mut run = SyncRun::start(c, engine, chunk, flush)?;
    while run.step(c)? {}
    run.finish(c)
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
    let [in_offset, in_length, out_offset, out_length] =
        [0.0, available_in, offset, chunk_size - offset].map(|value| c.number(value));
    call_method(
        c,
        handle,
        "write",
        &[
            flush, chunk, in_offset, in_length, buffer, out_offset, out_length,
        ],
    )?;
    Ok(())
}

/// `handle.write(...)` for the input the handle has left, into the stream's output window.
pub(super) fn continue_write(
    c: &mut Context<'_>,
    handle: RootId,
    engine: RootId,
) -> Result<(), RootedError> {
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

pub(super) fn finish_handle_callback(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Outcome {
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
    let full = have > 0.0 && push_output(c, engine, have)?;
    if crate::modules::stream_shared_vm::truthy_member(c, engine, "destroyed")? {
        return finish_handle_callback(c, handle, &[]);
    }
    refill_output(c, handle, engine, out_after)?;
    if out_after == 0.0 {
        return resume_writes(c, handle, engine, in_after, in_delta, full);
    }
    end_of_input(c, handle, engine, in_after, null)
}

/// Pushes the `have` bytes the handle wrote onto the readable side; `true` when it wants no more.
pub(super) fn push_output(
    c: &mut Context<'_>,
    engine: RootId,
    have: f64,
) -> Result<bool, RootedError> {
    let buffer = get(c, engine, "_outBuffer")?;
    let offset = number(c, engine, "_outOffset")?;
    let out = slice(c, buffer, offset, have)?;
    put_number(c, engine, "_outOffset", offset + have)?;
    let pushed = call_method(c, engine, "push", &[out])?;
    Ok(!c.truthy_rooted(pushed)?)
}

/// Starts a fresh output window when the handle left none or the current one is full.
pub(super) fn refill_output(
    c: &mut Context<'_>,
    handle: RootId,
    engine: RootId,
    out_after: f64,
) -> Result<(), RootedError> {
    let chunk_size = number(c, engine, "_chunkSize")?;
    if out_after == 0.0 || number(c, engine, "_outOffset")? >= chunk_size {
        put_number(c, handle, "availOutBefore", chunk_size)?;
        put_number(c, engine, "_outOffset", 0.0)?;
        let buffer = allocate(c, chunk_size)?;
        put(c, engine, "_outBuffer", buffer)?;
    }
    Ok(())
}

/// The handle wrote everything it had room for: advance its input, then continue the write,
/// or wait for the readable side when its window is full.
pub(super) fn resume_writes(
    c: &mut Context<'_>,
    handle: RootId,
    engine: RootId,
    in_after: f64,
    in_delta: f64,
    full: bool,
) -> Outcome {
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
    Ok(c.undefined())
}

/// The handle has no more input: report trailing junk when the stream rejects it, else end the
/// readable side.
pub(super) fn end_of_input(
    c: &mut Context<'_>,
    handle: RootId,
    engine: RootId,
    in_after: f64,
    null: RootId,
) -> Outcome {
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
    let (message, errno, code) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT_INDEX),
    );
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
