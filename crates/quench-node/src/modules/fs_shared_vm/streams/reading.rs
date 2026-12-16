//! `fs.ReadStream`: construction from `path` or a descriptor, and the `_read` that issues
//! each read over the descriptor, or through `options.fs.read`.

use super::construct::{needs_new, stream_class};
use super::operations::{complete, emit_io_done};
use super::options::{
    auto_close, custom_operation, initialize_position, initialize_source, options_copy,
    require_operation,
};
use super::{is_function, non_negative_integer, performing_io, thrown, Slot};
use crate::modules::fs_shared_vm::{args as fs_args, failure};
use crate::modules::js::{
    arg, call_method, captures, closure, get, get_slot, is_null, is_undefined, put, Context,
    Outcome,
};
use crate::modules::stream_shared_vm::{attempt, eos, number, put_bool, put_number, truthy_member};
use quench_runtime::{RootId, RootedError};
use crate::host::shared_vm::operation;

/// The default `highWaterMark` of a read stream: 64 KiB.
const READ_HIGH_WATER_MARK: f64 = 64.0 * 1024.0;
/// The index of the buffer a read callback `(er, bytesRead, buf)` receives.
const BUFFER_ARG: usize = 2;
/// The index of the position in a whole-descriptor read `(fd, size, position)`.
const POSITION_ARG: usize = 2;

/// `new ReadStream(path[, options])`.
pub(crate) fn read_stream(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (path, options) = (arg(c, args, 0), arg(c, args, 1));
    if let Some(class) = needs_new(c, this)? {
        return c.construct_rooted(class, class, &[path, options]);
    }
    let options = options_copy(c, options)?;
    read_defaults(c, options)?;
    initialize_source(c, this, path, options, "r")?;
    let closes = auto_close(c, options)?;
    require_operation(c, this, "read")?;
    if closes {
        require_operation(c, this, "close")?;
    }
    let start = initialize_position(c, this, options)?;
    let end = get(c, options, "end")?;
    put(c, this, "end", end)?;
    put_number(c, this, "bytesRead", 0.0)?;
    performing_io(c, this, false)?;
    check_end(c, this, end, start)?;
    let readable = stream_class(c, "Readable")?;
    c.call_rooted(readable, this, &[options])?;
    Ok(c.undefined())
}

/// `highWaterMark` and `autoDestroy` take their defaults when `options` leaves them out.
fn read_defaults(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    let mark = get(c, options, "highWaterMark")?;
    if is_undefined(c, mark) {
        put_number(c, options, "highWaterMark", READ_HIGH_WATER_MARK)?;
    }
    let destroy = get(c, options, "autoDestroy")?;
    if is_undefined(c, destroy) {
        put_bool(c, options, "autoDestroy", false)?;
    }
    Ok(())
}

/// `end` is `Infinity` when unset; otherwise a validated integer that `start` may not pass.
fn check_end(
    c: &mut Context<'_>,
    this: RootId,
    end: RootId,
    start: Option<f64>,
) -> Result<(), RootedError> {
    if is_undefined(c, end) {
        return put_number(c, this, "end", f64::INFINITY);
    }
    if c.rooted_value(end).and_then(|value| value.as_number()) == Some(f64::INFINITY) {
        return Ok(());
    }
    let end_value = non_negative_integer(c, end, "end")?;
    let Some(start) = start.filter(|start| *start > end_value) else {
        return Ok(());
    };
    let start = c.number(start);
    let received = crate::modules::util_shared_vm::range_error_received(c, start)?;
    let end_text = c.to_string(end)?;
    let message = format!(
        "The value of \"start\" is out of range. It must be <= \"end\" (here: {end_text}). Received {received}"
    );
    let built = c.range_error_rooted(&message).and_then(|error| {
        crate::modules::node_errors_shared_vm::decorate_range_error(
            c,
            error,
            crate::modules::codes::OUT_OF_RANGE,
        )?;
        Ok(error)
    });
    Err(thrown(c, built))
}

/// `ReadStream.prototype._read(n)`: read at most up to `end`.
pub(crate) fn read(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let requested = arg(c, args, 0);
    let requested = c.to_number(requested)?;
    let end = number(c, this, "end")?;
    let position = get(c, this, "pos")?;
    let size = read_size(c, this, end, position, requested)?;
    if size <= 0.0 {
        let null = c.null();
        call_method(c, this, "push", &[null])?;
        return Ok(c.undefined());
    }
    performing_io(c, this, true)?;
    let done = closure(
        c,
        operation!("fsStreamsReadChunk"),
        "",
        &[this],
    )?;
    let fd = get(c, this, "fd")?;
    let size = c.number(size);
    if let Some(read) = custom_operation(c, this, "read")? {
        read_with_operation(c, this, read, [fd, size, position, done])?;
    } else {
        let result = attempt(host_read(c, &[fd, size, position]))?;
        complete_host_read(c, done, result)?;
    }
    Ok(c.undefined())
}

/// The bytes the next read asks for: `requested`, but no further than `end` from `pos`.
fn read_size(
    c: &mut Context<'_>,
    this: RootId,
    end: f64,
    position: RootId,
    requested: f64,
) -> Result<f64, RootedError> {
    let size = match c.rooted_value(position).and_then(|value| value.as_number()) {
        Some(position) => (end - position + 1.0).min(requested),
        None => (end - number(c, this, "bytesRead")? + 1.0).min(requested),
    };
    Ok(size)
}

/// `options.fs.read(fd, buffer, 0, size, position, done)` with a buffer of `size` bytes.
fn read_with_operation(
    c: &mut Context<'_>,
    this: RootId,
    read: RootId,
    [fd, size, position, done]: [RootId; 4],
) -> Result<(), RootedError> {
    let operations = get_slot(c, this, Slot::Fs)?;
    let length = c.to_number(size)? as usize;
    let buffer = crate::modules::buffer_shared_vm::from_vec(c, vec![0; length])?;
    let zero = c.number(0.0);
    c.call_rooted(read, operations, &[fd, buffer, zero, size, position, done])?;
    Ok(())
}

/// Completes a whole-descriptor read: `(null, length, chunk)`, or `(error)`.
fn complete_host_read(
    c: &mut Context<'_>,
    done: RootId,
    result: Result<RootId, RootId>,
) -> Result<(), RootedError> {
    match result {
        Ok(chunk) => {
            let null = c.null();
            let length = if is_null(c, chunk) {
                0.0
            } else {
                number(c, chunk, "length")?
            };
            let length = c.number(length);
            complete(c, done, &[null, length, chunk])
        }
        Err(error) => complete(c, done, &[error]),
    }
}

/// The read callback `(er, bytesRead, buf)`.
pub(crate) fn read_chunk(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream] = captures(c)?;
    let (error, read, buffer) = (arg(c, args, 0), arg(c, args, 1), arg(c, args, BUFFER_ARG));
    performing_io(c, stream, false)?;
    if truthy_member(c, stream, "destroyed")? {
        emit_io_done(c, stream, error)?;
        return Ok(c.undefined());
    }
    if c.truthy_rooted(error)? {
        crate::modules::stream_shared_vm::destroy::error_or_destroy(c, stream, error, false)?;
        return Ok(c.undefined());
    }
    let read = c.to_number(read)?;
    if read > 0.0 {
        let position = get(c, stream, "pos")?;
        if let Some(position) = c.rooted_value(position).and_then(|value| value.as_number()) {
            put_number(c, stream, "pos", position + read)?;
        }
        let total = number(c, stream, "bytesRead")?;
        put_number(c, stream, "bytesRead", total + read)?;
        let chunk = if number(c, buffer, "length")? == read {
            buffer
        } else {
            let bytes = c.view_bytes_rooted(buffer).unwrap_or_default();
            crate::modules::buffer_shared_vm::from_vec(c, bytes[..read as usize].to_vec())?
        };
        call_method(c, stream, "push", &[chunk])?;
    } else {
        let null = c.null();
        call_method(c, stream, "push", &[null])?;
    }
    Ok(c.undefined())
}

/// `ReadStream.prototype.close([cb])`.
pub(crate) fn read_close(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    if is_function(c, callback) {
        let undefined = c.undefined();
        eos::finished(c, undefined, &[this, callback])?;
    }
    call_method(c, this, "destroy", &[])?;
    Ok(c.undefined())
}

/// The `pending` getter: whether the file is still opening.
pub(crate) fn pending(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let fd = get(c, this, "fd")?;
    let pending = is_null(c, fd);
    Ok(c.boolean(pending))
}

/// A whole-descriptor stream read: a new Buffer of what one read returns, or `null` at the
/// end (`ReadStream.prototype._read` without `options.fs`).
fn host_read(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    const CHUNK_LIMIT: f64 = (64 * 1024) as f64;
    let fd = arg(c, args, 0);
    let fd = fs_args::fd(c, fd)?;
    let requested = arg(c, args, 1);
    let size = c
        .rooted_value(requested)
        .and_then(|value| value.as_number())
        .filter(|size| *size > 0.0)
        .unwrap_or(CHUNK_LIMIT);
    let position = arg(c, args, POSITION_ARG);
    let position = c
        .rooted_value(position)
        .and_then(|value| value.as_number())
        .filter(|position| *position >= 0.0)
        .map(|position| position as u64);
    let chunk = crate::modules::js::node_state(c)
        .borrow()
        .fs
        .read_stream_chunk(fd, size.min(CHUNK_LIMIT) as usize, position);
    match failure::check(c, chunk, failure::Syscall::bare("read"))? {
        Some(bytes) => crate::modules::buffer_shared_vm::from_vec(c, bytes),
        None => Ok(c.null()),
    }
}
