//! Whole-file operations: `readFile` and `writeFile` over a path, a descriptor or a FileHandle.

use super::descriptors::{close_descriptor, open_descriptor};
use super::reply::with_descriptor;
use super::transfer::encode_string;
use super::*;

/// The file `readFile` and `writeFile` work on: a path they open, or a descriptor.
pub(crate) enum FileArgument {
    Path(FsPath),
    Descriptor(i32),
}

/// A FileHandle, a descriptor number or a path (`isFd`, `kHandle`).
pub(crate) fn file_argument(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<FileArgument, RootedError> {
    if let Some(fd) = super::super::file_handle::descriptor_of(c, value)? {
        return Ok(FileArgument::Descriptor(fd));
    }
    let zero = c.number(0.0);
    let integer = c.bitwise_or_rooted(value, zero)?;
    if c.rooted_value(value)
        .is_some_and(|value| value.as_number().is_some())
        && c.strict_equal_rooted(value, integer)?
    {
        return Ok(FileArgument::Descriptor(args::fd(c, value)?));
    }
    Ok(FileArgument::Path(args::path(c, value, "path")?))
}

/// Whether `signal` is aborted.
fn aborted(c: &mut Context<'_>, signal: RootId) -> Result<bool, RootedError> {
    let aborted = get(c, signal, "aborted")?;
    c.truthy_rooted(aborted)
}

/// Every byte from the descriptor's offset to its end, within `kIoMaxLength`.
fn read_to_end(c: &mut Context<'_>, fd: i32) -> Result<Vec<u8>, RootedError> {
    let bytes = with_descriptor(c, fd, |file| {
        let mut bytes = Vec::new();
        file.take(MAX_READ_FILE_BYTES)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    failure::check(c, bytes, Syscall::bare("read"))
}

fn too_large(c: &mut Context<'_>, size: u64) -> RootedError {
    failure::plain(
        c,
        crate::modules::codes::FS_FILE_TOO_LARGE,
        &format!("File size ({size}) is greater than 2 GiB"),
        true,
    )
}

pub(crate) fn read_whole(
    c: &mut Context<'_>,
    file: &FileArgument,
    flags: i32,
) -> Result<Vec<u8>, RootedError> {
    match file {
        FileArgument::Descriptor(fd) => {
            let metadata = with_descriptor(c, *fd, |file| file.metadata());
            failure::check(c, metadata, Syscall::bare("fstat"))?;
            read_to_end(c, *fd)
        }
        FileArgument::Path(path) => {
            let fd = open_descriptor(c, path, flags, DEFAULT_FILE_MODE)?;
            let size =
                with_descriptor(c, fd, |file| file.metadata()).map_or(0, |metadata| metadata.len());
            let bytes = if size > MAX_READ_FILE_BYTES {
                Err(too_large(c, size))
            } else {
                read_to_end(c, fd)
            };
            close_descriptor(c, fd)?;
            bytes
        }
    }
}

pub(super) fn read_file(c: &mut Context<'_>, args: &[RootId], flavor: Flavor) -> Call {
    let options = args::options(c, args[1])?;
    let flag = get(c, options, "flag")?;
    let flags = args::flags(c, flag, "r")?;
    let file = file_argument(c, args[0])?;
    let encoding = args::encoding(c, options, Encoding::Buffer)?;
    let signal = get(c, options, "signal")?;
    if flavor != Flavor::Sync && !is_undefined(c, signal) && aborted(c, signal)? {
        return Ok(Err(failure::aborted(c, signal)));
    }
    let bytes = read_whole(c, &file, flags);
    Ok(bytes
        .and_then(|bytes| match encoding {
            Encoding::Buffer if crate::modules::buffer_shared_vm::is_pooled(bytes.len()) => {
                unsafe_buffer(c, &bytes)
            }
            _ => encoding.project(c, bytes),
        })
        .map(|value| abortable(c, value, signal)))
}

/// `value`, cancelled when `signal` aborts before it is delivered.
fn abortable(c: &mut Context<'_>, value: RootId, signal: RootId) -> Reply {
    if is_undefined(c, signal) {
        Reply::Value(value)
    } else {
        Reply::Abortable { value, signal }
    }
}

/// `Buffer.allocUnsafe(bytes.length)` holding `bytes`, a slice of the shared pool: the buffer
/// Node's `readFile` returns for a small file.
fn unsafe_buffer(c: &mut Context<'_>, bytes: &[u8]) -> Result<RootId, RootedError> {
    let buffer = match crate::modules::buffer_shared_vm::allocate_before_library(c, bytes.len())? {
        Some(buffer) => buffer,
        None => {
            let module = crate::host::shared_vm::commonjs::buffer_module(c)?;
            let constructor = get(c, module, "Buffer")?;
            let length = c.number(bytes.len() as f64);
            call_method(c, constructor, "allocUnsafe", &[length])?
        }
    };
    c.with_buffer_bytes_mut_rooted(buffer, |target| target.copy_from_slice(bytes));
    Ok(buffer)
}

/// The bytes `writeFile` writes: a view's, or a string's under the encoding.
pub(crate) fn data_bytes(
    c: &mut Context<'_>,
    data: RootId,
    encoding: RootId,
) -> Result<Vec<u8>, RootedError> {
    if args::is_view(c, data)? {
        return Ok(c.view_bytes_rooted(data).unwrap_or_default());
    }
    if c.string_text(data)?.is_none() {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                data,
                "data",
                "of type string or an instance of Buffer, TypedArray, or DataView",
            )?,
        );
    }
    encode_string(c, data, encoding)
}

/// Write all of `bytes` from the descriptor's offset.
fn write_all(c: &mut Context<'_>, fd: i32, bytes: &[u8]) -> Result<(), RootedError> {
    let written = with_descriptor(c, fd, |file| file.write_all(bytes));
    failure::check(c, written, Syscall::bare("write"))
}

pub(crate) fn write_whole(
    c: &mut Context<'_>,
    file: &FileArgument,
    bytes: &[u8],
    flags: i32,
    mode: u32,
    flush: bool,
) -> Result<(), RootedError> {
    match file {
        FileArgument::Descriptor(fd) => write_all(c, *fd, bytes),
        FileArgument::Path(path) => {
            let fd = open_descriptor(c, path, flags, mode)?;
            let written = write_all(c, fd, bytes).and_then(|()| {
                if !flush {
                    return Ok(());
                }
                let synced = with_descriptor(c, fd, |file| file.sync_all());
                failure::check(c, synced, Syscall::bare("fsync"))
            });
            close_descriptor(c, fd)?;
            written
        }
    }
}

pub(super) fn write_file(c: &mut Context<'_>, args: &[RootId], append: bool) -> Call {
    let options = args::options(c, args[THIRD])?;
    let flush = args::boolean_option(c, options, "flush", false)?;
    let file = file_argument(c, args[0])?;
    let flag = get(c, options, "flag")?;
    let default_flag = if append { "a" } else { "w" };
    let appends_by_default =
        append && (!c.truthy_rooted(flag)? || matches!(file, FileArgument::Descriptor(_)));
    let flag = if appends_by_default {
        c.undefined()
    } else {
        flag
    };
    let flags = args::flags(c, flag, default_flag)?;
    let mode = get(c, options, "mode")?;
    let mode = args::mode(c, mode, "mode", Some(DEFAULT_FILE_MODE))?;
    let encoding = get(c, options, "encoding")?;
    let bytes = data_bytes(c, args[1], encoding)?;
    let signal = get(c, options, "signal")?;
    if !is_undefined(c, signal) && aborted(c, signal)? {
        return Ok(Err(failure::aborted(c, signal)));
    }
    let undefined = c.undefined();
    Ok(write_whole(c, &file, &bytes, flags, mode, flush).map(|()| abortable(c, undefined, signal)))
}
