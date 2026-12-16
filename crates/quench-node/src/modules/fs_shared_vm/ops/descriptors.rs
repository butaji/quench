//! Descriptors: opening and closing them, resizing and syncing what they name.

use super::reply::{c_path, completed, nothing, with_descriptor};
use super::*;

/// `validateInteger(len, 'len')`, clamped at zero.
fn length_argument(c: &mut Context<'_>, value: RootId) -> Result<u64, RootedError> {
    if is_undefined(c, value) {
        return Ok(0);
    }
    let length = args::integer(
        c,
        value,
        "len",
        -args::MAX_SAFE_INTEGER,
        args::MAX_SAFE_INTEGER,
    )?;
    Ok(length.max(0.0) as u64)
}

pub(super) fn truncate(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let first = args[0];
    if c.rooted_value(first)
        .is_some_and(|value| value.as_number().is_some())
    {
        let undefined = c.undefined();
        super::super::emit_deprecation(
            c,
            "Using fs.truncate with a file descriptor is deprecated. Please use fs.ftruncate with a file descriptor instead.",
            "DEP0081",
            undefined,
        )?;
        return ftruncate(c, args);
    }
    let path = args::path(c, first, "path")?;
    let length = length_argument(c, args[1])?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path.io);
    let file = match file {
        Ok(file) => file,
        Err(error) => {
            return Ok(Err(failure::system(
                c,
                &error,
                Syscall::at("open", &path.shown),
            )));
        }
    };
    Ok(completed(
        c,
        file.set_len(length),
        Syscall::bare("ftruncate"),
    ))
}

pub(super) fn ftruncate(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let fd = args::fd(c, args[0])?;
    let length = length_argument(c, args[1])?;
    let result = with_descriptor(c, fd, |file| file.set_len(length));
    Ok(completed(c, result, Syscall::bare("ftruncate")))
}

/// `open(2)` with Node's flags (and close-on-exec, as libuv opens every file).
pub(super) fn open_file(path: &Path, flags: i32, mode: u32) -> io::Result<std::fs::File> {
    use std::os::fd::FromRawFd;
    let path = c_path(path)?;
    // SAFETY: `path` is NUL-terminated and `mode` has the promoted C varargs type.
    let fd = unsafe { libc::open(path.as_ptr(), flags | libc::O_CLOEXEC, mode as libc::c_uint) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful open returned a new descriptor this File owns.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// `open(path, flags, mode)` into the host's descriptor table.
pub(crate) fn open_descriptor(
    c: &mut Context<'_>,
    path: &FsPath,
    flags: i32,
    mode: u32,
) -> Result<i32, RootedError> {
    let file = open_file(&path.io, flags, mode);
    let file = failure::check(c, file, Syscall::at("open", &path.shown))?;
    Ok(crate::modules::js::node_state(c)
        .borrow()
        .fs
        .insert_descriptor(file))
}

pub(super) fn open(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let path = args::path(c, args[0], "path")?;
    let flags = args::flags(c, args[1], "r")?;
    let mode = args::mode(c, args[THIRD], "mode", Some(DEFAULT_FILE_MODE))?;
    Ok(open_descriptor(c, &path, flags, mode).map(Reply::Descriptor))
}

pub(crate) fn close_descriptor(c: &mut Context<'_>, fd: i32) -> Result<(), RootedError> {
    let result = crate::modules::js::node_state(c)
        .borrow()
        .fs
        .close_descriptor(fd);
    failure::check(c, result, Syscall::bare("close"))
}

pub(super) fn close(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let fd = args::fd(c, args[0])?;
    Ok(close_descriptor(c, fd).and_then(|()| nothing(c)))
}

pub(super) fn sync(c: &mut Context<'_>, args: &[RootId], data_only: bool) -> Call {
    let fd = args::fd(c, args[0])?;
    let result = with_descriptor(c, fd, |file| {
        if data_only {
            file.sync_data()
        } else {
            file.sync_all()
        }
    });
    Ok(completed(
        c,
        result,
        Syscall::bare(if data_only { "fdatasync" } else { "fsync" }),
    ))
}
