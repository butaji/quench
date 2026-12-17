//! `ZlibBase.prototype` and `Zlib.prototype`: transform, flush, params, close, reset and the deprecated `bytesRead`.

use crate::modules::js::{
    arg, call_method, captures, closure, get, is_undefined, put, set_capture, Context, Outcome,
};
use crate::modules::stream_shared_vm::{eos, next_tick, number};
use crate::modules::zlib_constants as constants;
use quench_runtime::{RootId, RootedError};
use crate::host::shared_vm::operation;

use super::buffers::empty_buffer;
use super::families::max_flush;
use super::processing::{byte_length, close_handle, process_chunk, process_chunk_sync};
use super::tables::{
    BYTES_READ_DEPRECATION, BYTES_READ_GET_WARNING, BYTES_READ_SET_WARNING, THIRD_ARGUMENT_INDEX,
};
use super::validation::{in_range_or, internal_assertion, is_function};
use crate::modules::util_shared_vm::validate_function;
use super::{internal, Internal};

/// `_transform(chunk, encoding, cb)`: a flush chunk carries its own flag, and the last
/// chunk also the finishing one.
pub(crate) fn transform(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, callback) = (arg(c, args, 0), arg(c, args, THIRD_ARGUMENT_INDEX));
    let mut flush = number(c, this, "_defaultFlushFlag")?;
    let key = internal(c, Internal::FlushFlag)?;
    let carried = c.get_property_rooted(chunk, key)?;
    if let Some(flag) = c.rooted_value(carried).and_then(|value| value.as_number()) {
        flush = flag;
    }
    if crate::modules::stream_shared_vm::truthy_member(c, this, "writableEnded")?
        && number(c, this, "writableLength")? == byte_length(c, chunk)?
    {
        let finish = number(c, this, "_finishFlushFlag")?;
        flush = max_flush(flush, finish);
    }
    let flush = c.number(flush);
    process_chunk(c, this, chunk, flush, callback)?;
    Ok(c.undefined())
}

/// `_processChunk(chunk, flushFlag, cb)`: the asynchronous form with a callback, else the
/// synchronous one.
pub(crate) fn process_chunk_method(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, flush, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT_INDEX),
    );
    if is_function(c, callback) {
        process_chunk(c, this, chunk, flush, callback)?;
        Ok(c.undefined())
    } else {
        process_chunk_sync(c, this, chunk, flush)
    }
}

/// `_flush(callback)`: the last, empty chunk.
pub(crate) fn flush_last(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    let empty = empty_buffer(c)?;
    let encoding = c.string_rooted("");
    call_method(c, this, "_transform", &[empty, encoding, callback])
}

/// `_final(callback)`.
pub(crate) fn final_(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[])
}

/// `process.nextTick(callback)`, which rejects what is not a function.
pub(super) fn tick_callback(c: &mut Context<'_>, callback: RootId) -> Result<(), RootedError> {
    validate_function(c, callback, "callback")?;
    next_tick(c, callback, &[])
}

/// `flush([kind, ]callback)`.
pub(crate) fn flush(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (mut kind, mut callback) = (arg(c, args, 0), arg(c, args, 1));
    if is_function(c, kind) || (is_undefined(c, kind) && !c.truthy_rooted(callback)?) {
        callback = kind;
        kind = get(c, this, "_defaultFullFlushFlag")?;
    }
    if crate::modules::stream_shared_vm::truthy_member(c, this, "writableFinished")? {
        if c.truthy_rooted(callback)? {
            tick_callback(c, callback)?;
        }
    } else if crate::modules::stream_shared_vm::truthy_member(c, this, "writableEnded")? {
        if c.truthy_rooted(callback)? {
            crate::modules::stream_shared_vm::once(c, this, "end", callback)?;
        }
    } else {
        let buffers = internal(c, Internal::FlushBuffers)?;
        let chunk = c.get_property_rooted(buffers, kind)?;
        let encoding = c.string_rooted("");
        call_method(c, this, "write", &[chunk, encoding, callback])?;
    }
    Ok(c.undefined())
}

/// `close([callback])`.
pub(crate) fn close(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    if c.truthy_rooted(callback)? {
        let undefined = c.undefined();
        eos::finished(c, undefined, &[this, callback])?;
    }
    call_method(c, this, "destroy", &[])?;
    Ok(c.undefined())
}

/// `_destroy(err, callback)`.
pub(crate) fn destroy(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
    close_handle(c, this)?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])
}

pub(super) fn open_handle(c: &mut Context<'_>, this: RootId) -> Outcome {
    let handle = get(c, this, "_handle")?;
    if c.truthy_rooted(handle)? {
        Ok(handle)
    } else {
        Err(internal_assertion(c, Some("zlib binding closed")))
    }
}

/// `reset()`.
pub(crate) fn reset(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let handle = open_handle(c, this)?;
    call_method(c, handle, "reset", &[])
}

/// `params(level, strategy, callback)`: change them after a sync flush.
pub(crate) fn params(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (level, strategy, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT_INDEX),
    );
    in_range_or(
        c,
        level,
        "level",
        (constants::Z_MIN_LEVEL, constants::Z_MAX_LEVEL),
        f64::NAN,
    )?;
    in_range_or(
        c,
        strategy,
        "strategy",
        (constants::Z_DEFAULT_STRATEGY, constants::Z_FIXED),
        f64::NAN,
    )?;
    let current_level = get(c, this, "_level")?;
    let current_strategy = get(c, this, "_strategy")?;
    if !c.strict_equal_rooted(current_level, level)?
        || !c.strict_equal_rooted(current_strategy, strategy)?
    {
        let after = closure(
            c,
            operation!("zlibParamsAfterFlush"),
            "bound paramsAfterFlushCallback",
            &[this, level, strategy, callback],
        )?;
        let kind = c.number(constants::Z_SYNC_FLUSH);
        call_method(c, this, "flush", &[kind, after])?;
    } else {
        tick_callback(c, callback)?;
    }
    Ok(c.undefined())
}

/// `paramsAfterFlushCallback(level, strategy, callback)`, bound to the stream.
pub(crate) fn params_after_flush(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [engine, level, strategy, callback] = captures(c)?;
    let handle = open_handle(c, engine)?;
    call_method(c, handle, "params", &[level, strategy])?;
    if !crate::modules::stream_shared_vm::truthy_member(c, engine, "destroyed")? {
        put(c, engine, "_level", level)?;
        put(c, engine, "_strategy", strategy)?;
        if c.truthy_rooted(callback)? {
            let undefined = c.undefined();
            c.call_rooted(callback, undefined, &[])?;
        }
    }
    Ok(c.undefined())
}

/// The `_closed` getter.
pub(crate) fn closed(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let handle = get(c, this, "_handle")?;
    let open = c.truthy_rooted(handle)?;
    Ok(c.boolean(!open))
}

/// Warn once that `bytesRead` is deprecated; the accessor closes over `[warned]`.
pub(super) fn warn_bytes_read(c: &mut Context<'_>, message: &str) -> Result<(), RootedError> {
    let [warned] = captures(c)?;
    if c.truthy_rooted(warned)? {
        return Ok(());
    }
    let yes = c.boolean(true);
    set_capture(c, 0, yes)?;
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    if crate::modules::stream_shared_vm::truthy_member(c, process, "noDeprecation")? {
        return Ok(());
    }
    let message = c.string_rooted(message);
    let kind = c.string_rooted("DeprecationWarning");
    let code = c.string_rooted(BYTES_READ_DEPRECATION);
    call_method(c, process, "emitWarning", &[message, kind, code])?;
    Ok(())
}

/// The deprecated `bytesRead` getter: `bytesWritten`.
pub(crate) fn bytes_read(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    warn_bytes_read(c, BYTES_READ_GET_WARNING)?;
    get(c, this, "bytesWritten")
}

/// The deprecated `bytesRead` setter.
pub(crate) fn set_bytes_read(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    warn_bytes_read(c, BYTES_READ_SET_WARNING)?;
    let value = arg(c, args, 0);
    put(c, this, "bytesWritten", value)?;
    Ok(c.undefined())
}
