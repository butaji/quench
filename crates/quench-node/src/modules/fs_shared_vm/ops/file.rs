//! Whole-file operations: `readFile` and `writeFile` over a path, a descriptor or a FileHandle.

use super::super::offload::{Offload, Started};
use super::descriptors::{close_descriptor, open_descriptor, open_file};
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
    let bytes = with_descriptor(c, fd, |file| read_opened(file));
    failure::check(c, bytes, Syscall::bare("read"))
}

/// Every byte from an opened file's offset to its end, within `kIoMaxLength`: the read the JS
/// thread and a native worker share.
pub(crate) fn read_opened(file: &std::fs::File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(MAX_READ_FILE_BYTES)
        .read_to_end(&mut bytes)
        .map(|_| bytes)
}

/// The smallest file a deferred `readFile` reads on a native worker. A worker handoff (submit,
/// wake, poll) measured about 50 µs, the time to read about 75 KiB of cached file; from 1 MiB
/// the handoff is under 5% of the read, and a smaller read holds the loop under a millisecond.
const OFFLOAD_MIN_BYTES: u64 = 1 << 20;

/// A path opened for `readFile` and its size, within `kIoMaxLength`.
fn open_for_read(
    c: &mut Context<'_>,
    path: &FsPath,
    flags: i32,
) -> Result<(std::fs::File, u64), RootedError> {
    let file = open_file(&path.io, flags, DEFAULT_FILE_MODE);
    let file = failure::check(c, file, Syscall::at("open", &path.shown))?;
    let size = file.metadata().map_or(0, |metadata| metadata.len());
    if size > MAX_READ_FILE_BYTES {
        return Err(too_large(c, size));
    }
    Ok((file, size))
}

pub(crate) fn too_large(c: &mut Context<'_>, size: u64) -> RootedError {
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
            let (file, _) = open_for_read(c, path, flags)?;
            failure::check(c, read_opened(&file), Syscall::bare("read"))
        }
    }
}

/// The arguments `readFile` reads, in the order Node checks them.
struct ReadRequest {
    file: FileArgument,
    flags: i32,
    encoding: Encoding,
    signal: RootId,
}

fn read_request(c: &mut Context<'_>, args: &[RootId]) -> Result<ReadRequest, RootedError> {
    let options = args::options(c, args[1])?;
    let flag = get(c, options, "flag")?;
    let flags = args::flags(c, flag, "r")?;
    let file = file_argument(c, args[0])?;
    let encoding = args::encoding(c, options, Encoding::Buffer)?;
    let signal = get(c, options, "signal")?;
    Ok(ReadRequest {
        file,
        flags,
        encoding,
        signal,
    })
}

/// Whether `signal` is set and already aborted: the read's reply is then its abort error.
fn aborted_before(c: &mut Context<'_>, signal: RootId) -> Result<Option<RootedError>, RootedError> {
    if is_undefined(c, signal) || !aborted(c, signal)? {
        return Ok(None);
    }
    Ok(Some(failure::aborted(c, signal)))
}

pub(super) fn read_file(c: &mut Context<'_>, args: &[RootId], flavor: Flavor) -> Call {
    let request = read_request(c, args)?;
    if flavor != Flavor::Sync {
        if let Some(error) = aborted_before(c, request.signal)? {
            return Ok(Err(error));
        }
    }
    Ok(settle_read(c, &request))
}

/// `readFile` for callback and promise callers: a path of at least `OFFLOAD_MIN_BYTES` is read
/// on a native worker; a smaller file, a descriptor or an already aborted signal settles now.
pub(super) fn read_file_start(
    c: &mut Context<'_>,
    args: &[RootId],
    flavor: Flavor,
) -> Result<Started, RootedError> {
    if !flavor.is_deferred() {
        return Ok(Started::Now(read_file(c, args, flavor)?));
    }
    let request = read_request(c, args)?;
    if let Some(error) = aborted_before(c, request.signal)? {
        return Ok(Started::Now(Err(error)));
    }
    let FileArgument::Path(path) = &request.file else {
        return Ok(Started::Now(settle_read(c, &request)));
    };
    let (file, size) = match open_for_read(c, path, request.flags) {
        Ok(opened) => opened,
        Err(error) => return Ok(Started::Now(Err(error))),
    };
    if size < OFFLOAD_MIN_BYTES {
        let bytes = failure::check(c, read_opened(&file), Syscall::bare("read"));
        return Ok(Started::Now(
            bytes.and_then(|bytes| read_reply(c, &request, bytes)),
        ));
    }
    let (encoding, signal) = (request.encoding, request.signal);
    Ok(Started::Later(Offload {
        file,
        encoding,
        signal,
    }))
}

/// The reply of a read settled on this thread.
fn settle_read(c: &mut Context<'_>, request: &ReadRequest) -> Result<Reply, RootedError> {
    let bytes = read_whole(c, &request.file, request.flags)?;
    read_reply(c, request, bytes)
}

/// A read's reply: its bytes under the request's encoding, cancellable by its signal.
fn read_reply(
    c: &mut Context<'_>,
    request: &ReadRequest,
    bytes: Vec<u8>,
) -> Result<Reply, RootedError> {
    let value = read_value(c, request.encoding, bytes)?;
    Ok(abortable(c, value, request.signal))
}

/// The value of a read's bytes: a Buffer, or text under the encoding.
pub(crate) fn read_value(
    c: &mut Context<'_>,
    encoding: Encoding,
    bytes: Vec<u8>,
) -> Result<RootId, RootedError> {
    match encoding {
        Encoding::Buffer if crate::modules::buffer_shared_vm::is_pooled(bytes.len()) => {
            unsafe_buffer(c, &bytes)
        }
        Encoding::Buffer | Encoding::Text(..) => encoding.project(c, bytes),
    }
}

/// `value`, cancelled when `signal` aborts before it is delivered.
pub(crate) fn abortable(c: &mut Context<'_>, value: RootId, signal: RootId) -> Reply {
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
