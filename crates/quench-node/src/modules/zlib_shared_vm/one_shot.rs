//! One-shot forms: the buffer functions and their `*Sync` variants, the `create*` factories and `crc32`.

use crate::modules::js::{arg, call_method, get, is_undefined, put, Context, Outcome};
use crate::modules::stream_shared_vm::{number, put_number};
use crate::modules::util_shared_vm::{out_of_range, Decoration};
use quench_runtime::{BuiltinBrand, RootId, RootedError};

use super::buffers::{buffer_over, concat, create_buffer_too_large, empty_buffer};
use super::processing::process_chunk_sync;
use super::tables::THIRD_ARGUMENT_INDEX;
use super::validation::{brand, invalid_type, is_function};
use super::{internal, Internal};
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::util_shared_vm::validate_function;

/// `zlibBufferSync(engine, buffer)`.
pub(super) fn buffer_sync(c: &mut Context<'_>, engine: RootId, buffer: RootId) -> Outcome {
    let buffer = if crate::modules::js::is_string(c, buffer) {
        let bytes = crate::modules::buffer_shared_vm::encode_bytes(c, buffer, None)?;
        crate::modules::buffer_shared_vm::from_vec(c, bytes)?
    } else if brand(c, buffer, BuiltinBrand::ArrayBufferView)? {
        buffer
    } else if brand(c, buffer, BuiltinBrand::AnyArrayBuffer)? {
        buffer_over(c, &[buffer])?
    } else {
        return Err(invalid_type(
            c,
            buffer,
            "buffer",
            "of type string or an instance of Buffer, TypedArray, DataView, or ArrayBuffer",
        ));
    };
    let finish = get(c, engine, "_finishFlushFlag")?;
    let result = process_chunk_sync(c, engine, buffer, finish)?;
    with_info(c, engine, result)
}

/// The result, or `{ buffer, engine }` for an engine made with `info: true`.
pub(super) fn with_info(c: &mut Context<'_>, engine: RootId, buffer: RootId) -> Outcome {
    if !crate::modules::stream_shared_vm::truthy_member(c, engine, "_info")? {
        return Ok(buffer);
    }
    let result = c.object_rooted()?;
    put(c, result, "buffer", buffer)?;
    put(c, result, "engine", engine)?;
    Ok(result)
}

/// `syncBufferWrapper(buffer, opts)`, closing over the class.
pub(crate) fn sync_wrapper(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let class = c.host_function_data()?;
    let (buffer, options) = (arg(c, args, 0), arg(c, args, 1));
    let engine = c.construct_rooted(class, class, &[options])?;
    buffer_sync(c, engine, buffer)
}

/// `asyncBufferWrapper(buffer, opts, callback)`, closing over the class.
pub(crate) fn async_wrapper(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let class = c.host_function_data()?;
    let (mut buffer, mut options, mut callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT_INDEX),
    );
    if is_function(c, options) {
        callback = options;
        options = c.object_rooted()?;
    }
    let engine = c.construct_rooted(class, class, &[options])?;
    validate_function(c, callback, "callback")?;
    if brand(c, buffer, BuiltinBrand::ArrayBufferView)?
        && !brand(c, buffer, BuiltinBrand::Uint8Array)?
    {
        let memory = get(c, buffer, "buffer")?;
        let offset = get(c, buffer, "byteOffset")?;
        let length = get(c, buffer, "byteLength")?;
        buffer = buffer_over(c, &[memory, offset, length])?;
    } else if brand(c, buffer, BuiltinBrand::AnyArrayBuffer)? {
        buffer = buffer_over(c, &[buffer])?;
    }
    let null = c.null();
    put(c, engine, "buffers", null)?;
    put_number(c, engine, "nread", 0.0)?;
    put(c, engine, "cb", callback)?;
    for (event, listener) in [
        ("data", Internal::BufferOnData),
        ("error", Internal::BufferOnError),
        ("end", Internal::BufferOnEnd),
    ] {
        let listener = internal(c, listener)?;
        crate::modules::stream_shared_vm::on(c, engine, event, listener)?;
    }
    call_method(c, engine, "end", &[buffer])?;
    Ok(c.undefined())
}

pub(super) fn remove_end_listeners(c: &mut Context<'_>, engine: RootId) -> Result<(), RootedError> {
    let end = c.string_rooted("end");
    call_method(c, engine, "removeAllListeners", &[end]).map(drop)
}

/// `zlibBufferOnData(chunk)`.
pub(crate) fn buffer_on_data(c: &mut Context<'_>, engine: RootId, args: &[RootId]) -> Outcome {
    let chunk = arg(c, args, 0);
    let buffers = get(c, engine, "buffers")?;
    if c.truthy_rooted(buffers)? {
        call_method(c, buffers, "push", &[chunk])?;
    } else {
        let buffers = c.array_rooted(&[chunk])?;
        put(c, engine, "buffers", buffers)?;
    }
    let read = number(c, engine, "nread")? + number(c, chunk, "length")?;
    put_number(c, engine, "nread", read)?;
    let maximum = number(c, engine, "_maxOutputLength")?;
    if read > maximum {
        call_method(c, engine, "close", &[])?;
        remove_end_listeners(c, engine)?;
        let error = create_buffer_too_large(c, maximum)?;
        call_method(c, engine, "cb", &[error])?;
    }
    Ok(c.undefined())
}

/// `zlibBufferOnError(err)`.
pub(crate) fn buffer_on_error(c: &mut Context<'_>, engine: RootId, args: &[RootId]) -> Outcome {
    let error = arg(c, args, 0);
    remove_end_listeners(c, engine)?;
    call_method(c, engine, "cb", &[error])?;
    Ok(c.undefined())
}

/// `zlibBufferOnEnd()`.
pub(crate) fn buffer_on_end(c: &mut Context<'_>, engine: RootId, _: &[RootId]) -> Outcome {
    let read = number(c, engine, "nread")?;
    let buffer = if read == 0.0 {
        empty_buffer(c)?
    } else {
        let buffers = get(c, engine, "buffers")?;
        let buffers = c.array_like_values_rooted(buffers)?;
        concat(c, &buffers, read)?
    };
    call_method(c, engine, "close", &[])?;
    let result = with_info(c, engine, buffer)?;
    let null = c.null();
    call_method(c, engine, "cb", &[null, result])?;
    Ok(c.undefined())
}

/// `value(options)`: a `create*` factory, closing over the class.
pub(crate) fn factory(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let class = c.host_function_data()?;
    let options = arg(c, args, 0);
    c.construct_rooted(class, class, &[options])
}

/// The `value` argument, the seed: `0` when undefined, else an integer in `0..=u32::MAX`.
fn crc_seed(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 1);
    let value = if is_undefined(c, value) {
        c.number(0.0)
    } else {
        value
    };
    let Some(number) = c.rooted_value(value).and_then(|value| value.as_number()) else {
        return Err(invalid_type(c, value, "value", "of type number"));
    };
    ensure(!(!number.is_finite() || number.fract() != 0.0), || {
        out_of_range(c, "value", "an integer", value, Decoration::Shown)
    })?;
    ensure((0.0..=f64::from(u32::MAX)).contains(&number), || {
        out_of_range(
            c,
            "value",
            &format!(">= 0 && <= {}", u32::MAX),
            value,
            Decoration::Shown,
        )
    })?;
    Ok(value)
}

/// `crc32(data, value = 0)`.
pub(crate) fn crc32(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let data = arg(c, args, 0);
    ensure(
        !(!crate::modules::js::is_string(c, data)
            && !brand(c, data, BuiltinBrand::ArrayBufferView)?),
        || {
            invalid_type(
                c,
                data,
                "data",
                "of type string or an instance of Buffer, TypedArray, or DataView",
            )
        },
    )?;
    let value = crc_seed(c, args)?;
    let undefined = c.undefined();
    crate::modules::zlib_native_shared_vm::crc32(c, undefined, &[data, value])
}
