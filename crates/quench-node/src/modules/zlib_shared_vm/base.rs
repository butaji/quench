//! `ZlibBase` construction: the Transform over a handle and its chunk and output options.

use crate::modules::js::{call_method, get, put, Context, Outcome};
use crate::modules::stream_shared_vm::put_number;
use crate::modules::util_shared_vm::{out_of_range, Decoration};
use crate::modules::zlib_constants as constants;
use quench_runtime::{RootId, RootedError};

use super::buffers::allocate;
use super::families::{Family, Flushes};
use super::validation::{finite_number, option_in_range};
use super::{internal, Internal};

/// `ZlibBase(opts, mode, handle, defaults)`: the Transform over a handle.
pub(super) fn initialize_base(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    handle: RootId,
    family: Family,
) -> Result<(), RootedError> {
    let Flushes {
        mut flush,
        mut finish,
        full,
        bounds,
    } = family.flushes();
    let mut chunk_size = constants::Z_DEFAULT_CHUNK;
    let mut max_output = crate::modules::buffer_module::MAX_LENGTH;
    let mut options = options;
    let given = c.truthy_rooted(options)?;
    if given {
        chunk_size = chunk_size_option(c, options)?;
        flush = option_in_range(c, options, "flush", bounds, flush)?;
        finish = option_in_range(c, options, "finishFlush", bounds, finish)?;
        max_output = option_in_range(c, options, "maxOutputLength", (1.0, max_output), max_output)?;
        options = redirect_stream_options(c, options)?;
    }
    init_transform(c, this, options)?;
    attach_handle(c, this, handle)?;
    let buffer = allocate(c, chunk_size)?;
    put(c, this, "_outBuffer", buffer)?;
    put_number(c, this, "_outOffset", 0.0)?;
    put_number(c, this, "_chunkSize", chunk_size)?;
    put_number(c, this, "_defaultFlushFlag", flush)?;
    put_number(c, this, "_finishFlushFlag", finish)?;
    put_number(c, this, "_defaultFullFlushFlag", full)?;
    store_options(c, this, options, given, max_output)
}

/// `options.chunkSize`: the default when unset, else at least `Z_MIN_CHUNK`.
pub(super) fn chunk_size_option(c: &mut Context<'_>, options: RootId) -> Result<f64, RootedError> {
    let size = get(c, options, "chunkSize")?;
    match finite_number(c, size, "options.chunkSize")? {
        None => Ok(constants::Z_DEFAULT_CHUNK),
        Some(small) if small < constants::Z_MIN_CHUNK => {
            let minimum = constants::Z_MIN_CHUNK;
            Err(out_of_range(
                c,
                "options.chunkSize",
                &format!(">= {minimum}"),
                size,
                Decoration::Shown,
            ))
        }
        Some(size) => Ok(size),
    }
}

/// `options` as a copy with `encoding` null and the object modes off, when any of them is
/// set: the decoded form the stream reads.
pub(super) fn redirect_stream_options(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<RootId, RootedError> {
    let mut redirected = false;
    for member in ["encoding", "objectMode", "writableObjectMode"] {
        redirected =
            redirected || crate::modules::stream_shared_vm::truthy_member(c, options, member)?;
    }
    if !redirected {
        return Ok(options);
    }
    let options = assign(c, &[options])?;
    let null = c.null();
    put(c, options, "encoding", null)?;
    for member in ["objectMode", "writableObjectMode"] {
        crate::modules::stream_shared_vm::put_bool(c, options, member, false)?;
    }
    Ok(options)
}

/// `Transform.call(this, { autoDestroy: true, ...options })`.
pub(super) fn init_transform(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let defaults = c.object_rooted()?;
    crate::modules::stream_shared_vm::put_bool(c, defaults, "autoDestroy", true)?;
    let transform_options = assign(c, &[defaults, options])?;
    let stream = crate::modules::stream_shared_vm::module(c)?;
    let transform = get(c, stream, "Transform")?;
    c.call_rooted(transform, this, &[transform_options])?;
    Ok(())
}

/// The stream's error slot and `bytesWritten`, and the handle it owns with its `onerror`.
pub(super) fn attach_handle(
    c: &mut Context<'_>,
    this: RootId,
    handle: RootId,
) -> Result<(), RootedError> {
    let error_key = internal(c, Internal::Error)?;
    let null = c.null();
    c.set_property_rooted(this, error_key, null, this)?;
    put_number(c, this, "bytesWritten", 0.0)?;
    put(c, this, "_handle", handle)?;
    let owner = crate::modules::net_reference_shared_vm::owner_symbol(c)?;
    c.set_property_rooted(handle, owner, this, handle)?;
    let on_error = internal(c, Internal::OnError)?;
    put(c, handle, "onerror", on_error)
}

/// The `info` and `rejectGarbageAfterEnd` options, and the output cap.
pub(super) fn store_options(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    given: bool,
    max_output: f64,
) -> Result<(), RootedError> {
    let (info, reject) = if given {
        let info = get(c, options, "info")?;
        let reject = get(c, options, "rejectGarbageAfterEnd")?;
        let yes = c.boolean(true);
        (info, c.strict_equal_rooted(reject, yes)?)
    } else {
        (c.undefined(), false)
    };
    put(c, this, "_info", info)?;
    put_number(c, this, "_maxOutputLength", max_output)?;
    crate::modules::stream_shared_vm::put_bool(c, this, "_rejectGarbageAfterEnd", reject)
}

/// `Object.assign({}, ...sources)` as the object spread copies them.
pub(super) fn assign(c: &mut Context<'_>, sources: &[RootId]) -> Outcome {
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    let target = c.object_rooted()?;
    let mut args = vec![target];
    args.extend_from_slice(sources);
    call_method(c, object, "assign", &args)
}
