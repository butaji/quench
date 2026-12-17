//! `fs.WriteStream`: construction, the writes `_write` issues (through `options.fs` or the
//! descriptor), retries of writes that make no progress, and closing after the last write.

use super::construct::{needs_new, stream_class};
use super::operations::{emit_io_done, host_operation, settle};
use super::options::{
    auto_close, custom_operation, initialize_position, initialize_source, options_copy,
    require_operation,
};
use super::{invalid_type, performing_io, Slot};
use crate::modules::util_shared_vm::validate_function;
use crate::modules::fs_shared_vm::ops;
use crate::modules::js::{
    arg, call_method, captures, closure, get, get_slot, is_nullish, is_undefined, put, Context,
    Outcome,
};
use crate::modules::stream_shared_vm::{next_tick, number, put_bool, put_number, truthy_member};
use quench_runtime::{RootId, RootedError, ValueType};
use crate::host::shared_vm::operation;
use crate::modules::node_errors_shared_vm::ensure;

/// The writes in a row that may make no progress before a write fails.
const MAX_WRITE_RETRIES: f64 = 5.0;
/// The index of the callback in `_write(data, encoding, cb)`.
const STREAM_WRITE_CALLBACK_ARG: usize = 2;

/// `new WriteStream(path[, options])`.
pub(crate) fn write_stream(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (path, options) = (arg(c, args, 0), arg(c, args, 1));
    if let Some(class) = needs_new(c, this)? {
        return c.construct_rooted(class, class, &[path, options]);
    }
    let options = options_copy(c, options)?;
    put_bool(c, options, "decodeStrings", true)?;
    initialize_source(c, this, path, options, "w")?;
    let closes = auto_close(c, options)?;
    require_write_operations(c, this)?;
    if closes {
        require_operation(c, this, "close")?;
    }
    initialize_flush(c, this, options)?;
    unset_falsy_write_hooks(c, this)?;
    initialize_position(c, this, options)?;
    put_number(c, this, "bytesWritten", 0.0)?;
    performing_io(c, this, false)?;
    let writable = stream_class(c, "Writable")?;
    c.call_rooted(writable, this, &[options])?;
    let encoding = get(c, options, "encoding")?;
    if c.truthy_rooted(encoding)? {
        call_method(c, this, "setDefaultEncoding", &[encoding])?;
    }
    Ok(c.undefined())
}

/// A custom `write` or `writev` must be a function, and at least one of them must exist.
fn require_write_operations(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let Some(write) = custom_operation(c, this, "write")? else {
        return Ok(());
    };
    let writev = custom_operation(c, this, "writev")?.unwrap_or_else(|| c.undefined());
    ensure(!(!c.truthy_rooted(write)? && !c.truthy_rooted(writev)?), || invalid_type(
            c,
            write,
            "options.fs.write",
            "of type function",
        ))?;
    for (name, value) in [("write", write), ("writev", writev)] {
        if c.truthy_rooted(value)? {
            validate_function(c, value, &format!("options.fs.{name}"))?;
        }
    }
    Ok(())
}

/// `flush` must be a boolean, and a stream that flushes needs `fs.fsync`.
fn initialize_flush(c: &mut Context<'_>, this: RootId, options: RootId) -> Result<(), RootedError> {
    let flush = get(c, options, "flush")?;
    if is_nullish(c, flush) {
        return put_bool(c, this, "flush", false);
    }
    ensure(matches!(c.value_type_rooted(flush), Some(ValueType::Boolean)), || invalid_type(c, flush, "options.flush", "of type boolean"))?;
    put(c, this, "flush", flush)?;
    require_operation(c, this, "fsync")
}

/// A custom `write` or `writev` that is falsy leaves `_write` or `_writev` as `null`.
fn unset_falsy_write_hooks(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    for (operation, method) in [("write", "_write"), ("writev", "_writev")] {
        if let Some(value) = custom_operation(c, this, operation)? {
            if !c.truthy_rooted(value)? {
                let null = c.null();
                put(c, this, method, null)?;
            }
        }
    }
    Ok(())
}

/// `writeAll(data, size, pos, cb)`: write until `size` bytes are out.
fn write_all(
    c: &mut Context<'_>,
    stream: RootId,
    data: RootId,
    position: RootId,
    callback: RootId,
    retries: f64,
) -> Result<(), RootedError> {
    let retries = c.number(retries);
    let done = closure(
        c,
        operation!("fsStreamsWriteWritten"),
        "",
        &[stream, data, position, callback, retries],
    )?;
    let fd = get(c, stream, "fd")?;
    if let Some(write) = custom_operation(c, stream, "write")? {
        let operations = get_slot(c, stream, Slot::Fs)?;
        let zero = c.number(0.0);
        let size = get(c, data, "length")?;
        c.call_rooted(write, operations, &[fd, data, zero, size, position, done])?;
        return Ok(());
    }
    let undefined = c.undefined();
    let result = host_operation(
        c,
        ops::Op::Write,
        &[fd, data, undefined, undefined, position],
    )?;
    settle(c, result.map(|written| vec![written, data]), done)
}

/// The write callback `(er, bytesWritten, buffer)`.
pub(crate) fn written(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, data, position, callback, retries] = captures(c)?;
    let (error, written) = (arg(c, args, 0), arg(c, args, 1));
    let (error, written) = write_progress(c, error, written)?;
    let undefined = c.undefined();
    if truthy_member(c, stream, "destroyed")? || c.truthy_rooted(error)? {
        let error = if c.truthy_rooted(error)? {
            error
        } else {
            crate::modules::stream_shared_vm::errors::create(
                c,
                crate::modules::stream_shared_vm::errors::StreamError::Destroyed("write"),
            )?
        };
        c.call_rooted(callback, undefined, &[error])?;
        return Ok(undefined);
    }
    let total = number(c, stream, "bytesWritten")?;
    put_number(c, stream, "bytesWritten", total + written)?;
    let retries = retry_count(c, written, retries)?;
    let remaining = number(c, data, "length")? - written;
    if retries > MAX_WRITE_RETRIES {
        fail_write(c, callback)?;
    } else if remaining > 0.0 {
        write_remaining(c, stream, data, position, callback, written, retries)?;
    } else {
        c.call_rooted(callback, undefined, &[])?;
    }
    Ok(undefined)
}

/// The bytes a write wrote, and its error: a write that hit `EAGAIN` made no progress and
/// reports no error.
fn write_progress(
    c: &mut Context<'_>,
    error: RootId,
    written: RootId,
) -> Result<(RootId, f64), RootedError> {
    let written = if is_undefined(c, written) {
        0.0
    } else {
        c.to_number(written)?
    };
    if crate::modules::stream_shared_vm::errors::has_code(c, error, "EAGAIN")? {
        return Ok((c.null(), 0.0));
    }
    Ok((error, written))
}

/// The writes in a row that made no progress, this one included unless it wrote bytes.
fn retry_count(c: &mut Context<'_>, written: f64, retries: RootId) -> Result<f64, RootedError> {
    if written > 0.0 {
        return Ok(0.0);
    }
    Ok(c.to_number(retries)? + 1.0)
}

/// The error a write reports once `MAX_WRITE_RETRIES` writes in a row made no progress.
fn fail_write(c: &mut Context<'_>, callback: RootId) -> Result<(), RootedError> {
    let error = c.error_rooted("A system error occurred: write failed")?;
    crate::modules::node_errors_shared_vm::decorate_error(
        c,
        error,
        crate::modules::codes::SYSTEM_ERROR,
    )?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])?;
    Ok(())
}

/// Writes the part of `data` that `written` bytes did not cover, from the advanced position.
fn write_remaining(
    c: &mut Context<'_>,
    stream: RootId,
    data: RootId,
    position: RootId,
    callback: RootId,
    written: f64,
    retries: f64,
) -> Result<(), RootedError> {
    let offset = c.number(written);
    let rest = call_method(c, data, "slice", &[offset])?;
    let position = match c.rooted_value(position).and_then(|value| value.as_number()) {
        Some(position) => c.number(position + written),
        None => position,
    };
    write_all(c, stream, rest, position, callback, retries)
}

/// The callback a stream write finishes with: report, or close a destroyed stream.
fn write_finished(c: &mut Context<'_>, stream: RootId, callback: RootId) -> Outcome {
    closure(
        c,
        operation!("fsStreamsWriteDone"),
        "",
        &[stream, callback],
    )
}

pub(crate) fn write_done(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, callback] = captures(c)?;
    let error = arg(c, args, 0);
    performing_io(c, stream, false)?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])?;
    if truthy_member(c, stream, "destroyed")? {
        emit_io_done(c, stream, error)?;
    }
    Ok(undefined)
}

fn advance(c: &mut Context<'_>, stream: RootId, size: f64) -> Result<(), RootedError> {
    let position = get(c, stream, "pos")?;
    if let Some(position) = c.rooted_value(position).and_then(|value| value.as_number()) {
        put_number(c, stream, "pos", position + size)?;
    }
    Ok(())
}

/// `WriteStream.prototype._write(data, encoding, cb)`.
pub(crate) fn write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (data, callback) = (arg(c, args, 0), arg(c, args, STREAM_WRITE_CALLBACK_ARG));
    performing_io(c, this, true)?;
    let done = write_finished(c, this, callback)?;
    let position = get(c, this, "pos")?;
    write_all(c, this, data, position, done, 0.0)?;
    let size = number(c, data, "length")?;
    advance(c, this, size)?;
    Ok(c.undefined())
}

/// `WriteStream.prototype._writev(data, cb)`: the chunks as one write.
pub(crate) fn writev(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (entries, callback) = (arg(c, args, 0), arg(c, args, 1));
    let mut chunks = Vec::new();
    for entry in c.array_like_values_rooted(entries)? {
        chunks.push(get(c, entry, "chunk")?);
    }
    let list = c.array_rooted(&chunks)?;
    let buffer = crate::modules::buffer_shared_vm::fast_buffer(c)?;
    let joined = call_method(c, buffer, "concat", &[list])?;
    performing_io(c, this, true)?;
    let done = write_finished(c, this, callback)?;
    let position = get(c, this, "pos")?;
    write_all(c, this, joined, position, done, 0.0)?;
    let size = number(c, joined, "length")?;
    advance(c, this, size)?;
    Ok(c.undefined())
}

/// `WriteStream.prototype.close([cb])`: end, then close.
pub(crate) fn write_close(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    if c.truthy_rooted(callback)? {
        if truthy_member(c, this, "closed")? {
            next_tick(c, callback, &[])?;
            return Ok(c.undefined());
        }
        crate::modules::stream_shared_vm::on(c, this, "close", callback)?;
    }
    if !truthy_member(c, this, "autoClose")? {
        let destroy = get(c, this, "destroy")?;
        crate::modules::stream_shared_vm::on(c, this, "finish", destroy)?;
    }
    call_method(c, this, "end", &[])?;
    Ok(c.undefined())
}
