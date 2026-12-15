//! The options a stream is built from: the copied `options` object, the file it opens or the
//! descriptor it is given, and the `fs` operations it uses in place of the host's.

use super::{invalid_type, is_function, is_number, non_negative_integer, Slot};
use crate::modules::js::{
    get, get_slot, is_null, is_nullish, is_string, is_undefined, put, put_slot, Context, Outcome,
};
use crate::modules::stream_shared_vm::put_number;
use crate::modules::util_shared_vm::validate_function;
use quench_runtime::{RootId, RootedError};

/// The default creation mode, `0o666`.
const DEFAULT_MODE: f64 = 0o666 as f64;

/// `copyObject(getOptions(options, kEmptyObject))`.
pub(super) fn options_copy(c: &mut Context<'_>, options: RootId) -> Outcome {
    let copy = c.object_rooted()?;
    if is_nullish(c, options) || is_function(c, options) {
        return Ok(copy);
    }
    copy_options(c, copy, options)?;
    validate_encoding(c, copy)?;
    let signal = get(c, copy, "signal")?;
    if !is_undefined(c, signal) {
        crate::modules::util_shared_vm::validate_abort_signal(c, signal, "options.signal")?;
    }
    Ok(copy)
}

/// A string option is the `encoding`; an object's own enumerable properties are copied.
fn copy_options(c: &mut Context<'_>, copy: RootId, options: RootId) -> Result<(), RootedError> {
    if is_string(c, options) {
        put(c, copy, "encoding", options)?;
    } else if c.is_object_rooted(options)? {
        for key in c.enumerable_own_keys_rooted(options, false, true)? {
            let value = c.get_property_rooted(options, key)?;
            c.set_property_rooted(copy, key, value, copy)?;
        }
    } else {
        return Err(invalid_type(
            c,
            options,
            "options",
            "one of type string or object",
        ));
    }
    Ok(())
}

/// A truthy `encoding` other than `buffer` must be one Node's `isEncoding` accepts.
fn validate_encoding(c: &mut Context<'_>, copy: RootId) -> Result<(), RootedError> {
    let encoding = get(c, copy, "encoding")?;
    let is_buffer = c.string_text(encoding)?.as_deref() == Some("buffer");
    if !is_buffer && c.truthy_rooted(encoding)? {
        let undefined = c.undefined();
        let known = crate::modules::buffer_module::is_encoding(c, undefined, &[encoding])?;
        if !c.truthy_rooted(known)? {
            let error = crate::modules::util_shared_vm::argument_value_error(
                c,
                encoding,
                "encoding",
                "is invalid encoding",
            );
            return Err(match error {
                Ok(error) | Err(error) => error,
            });
        }
    }
    Ok(())
}

/// `options.fs` when it is truthy, else `null`: the host's own operations.
fn operations_option(c: &mut Context<'_>, options: RootId) -> Outcome {
    let operations = get(c, options, "fs")?;
    if c.truthy_rooted(operations)? {
        Ok(operations)
    } else {
        Ok(c.null())
    }
}

/// `importFd(stream, options)` then `getValidatedFd`: a numeric descriptor and its `fs`.
fn import_fd(c: &mut Context<'_>, stream: RootId, options: RootId) -> Result<RootId, RootedError> {
    let fd = get(c, options, "fd")?;
    if crate::modules::fs_shared_vm::file_handle::descriptor_of(c, fd)?.is_some() {
        let operations = crate::modules::fs_shared_vm::file_handle::stream_operations(c, fd)?;
        put_slot(c, stream, Slot::Fs, operations)?;
        return get(c, fd, "fd");
    }
    if !is_number(c, fd) {
        return Err(invalid_type(
            c,
            fd,
            "options.fd",
            "of type number or an instance of FileHandle",
        ));
    }
    let operations = operations_option(c, options)?;
    put_slot(c, stream, Slot::Fs, operations)?;
    let maximum = c.number(f64::from(i32::MAX));
    crate::modules::util_shared_vm::validate_integer(c, fd, "fd", 0.0, maximum)?;
    Ok(fd)
}

/// The file the stream opens: `path`, `flags` and `mode`, or the descriptor it was given.
pub(super) fn initialize_source(
    c: &mut Context<'_>,
    stream: RootId,
    path: RootId,
    options: RootId,
    default_flags: &str,
) -> Result<(), RootedError> {
    let fd = get(c, options, "fd")?;
    if !is_nullish(c, fd) {
        let fd = import_fd(c, stream, options)?;
        return put(c, stream, "fd", fd);
    }
    let null = c.null();
    put(c, stream, "fd", null)?;
    initialize_operations(c, stream, options)?;
    let path = crate::modules::fs_path::validate(c, path, "path")?;
    put(c, stream, "path", path)?;
    initialize_open_mode(c, stream, options, default_flags)
}

/// The `fs` operations a path-opened stream uses; a custom `open` must be a function.
fn initialize_operations(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let operations = operations_option(c, options)?;
    put_slot(c, stream, Slot::Fs, operations)?;
    if !is_null(c, operations) {
        let open = get(c, operations, "open")?;
        validate_function(c, open, "options.fs.open")?;
    }
    Ok(())
}

/// `flags` (defaulting to `default_flags`) and `mode` (defaulting to `0o666`).
fn initialize_open_mode(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
    default_flags: &str,
) -> Result<(), RootedError> {
    let flags = get(c, options, "flags")?;
    let flags = if is_undefined(c, flags) {
        c.string_rooted(default_flags)
    } else {
        flags
    };
    put(c, stream, "flags", flags)?;
    let mode = get(c, options, "mode")?;
    let mode = if is_undefined(c, mode) {
        c.number(DEFAULT_MODE)
    } else {
        mode
    };
    put(c, stream, "mode", mode)
}

/// `options.autoDestroy = options.autoClose === undefined ? true : options.autoClose`.
pub(super) fn auto_close(c: &mut Context<'_>, options: RootId) -> Result<bool, RootedError> {
    let value = get(c, options, "autoClose")?;
    let value = if is_undefined(c, value) {
        c.boolean(true)
    } else {
        value
    };
    put(c, options, "autoDestroy", value)?;
    c.truthy_rooted(value)
}

/// The function `options.fs[name]`, checked as the constructor checks it.
pub(super) fn custom_operation(
    c: &mut Context<'_>,
    stream: RootId,
    name: &str,
) -> Result<Option<RootId>, RootedError> {
    let operations = get_slot(c, stream, Slot::Fs)?;
    if is_null(c, operations) {
        return Ok(None);
    }
    get(c, operations, name).map(Some)
}

pub(super) fn require_operation(
    c: &mut Context<'_>,
    stream: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if let Some(operation) = custom_operation(c, stream, name)? {
        validate_function(c, operation, &format!("options.fs.{name}"))?;
    }
    Ok(())
}

/// The position option `start`, validated, as `pos`.
pub(super) fn initialize_position(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
) -> Result<Option<f64>, RootedError> {
    let start = get(c, options, "start")?;
    put(c, stream, "start", start)?;
    let undefined = c.undefined();
    put(c, stream, "pos", undefined)?;
    if is_undefined(c, start) {
        return Ok(None);
    }
    let start = non_negative_integer(c, start, "start")?;
    put_number(c, stream, "pos", start)?;
    Ok(Some(start))
}
