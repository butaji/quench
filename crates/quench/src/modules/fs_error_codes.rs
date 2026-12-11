/// Node/libuv-style code and negative errno for an I/O error.
pub(crate) fn code_for(error: &std::io::Error) -> (&'static str, i32) {
    if let Some(raw) = error.raw_os_error() {
        return (code_name(raw), -raw);
    }
    use std::io::ErrorKind::*;
    match error.kind() {
        NotFound => ("ENOENT", -2),
        PermissionDenied => ("EACCES", -13),
        AlreadyExists => ("EEXIST", -17),
        _ => ("EIO", -5),
    }
}

#[cfg(unix)]
fn code_name(raw: i32) -> &'static str {
    super::util_system_error_shared_vm::system_error_code(-f64::from(raw)).unwrap_or("EIO")
}

#[cfg(not(unix))]
fn code_name(raw: i32) -> &'static str {
    match raw {
        2 => "ENOENT",
        5 => "EIO",
        13 => "EACCES",
        17 => "EEXIST",
        20 => "ENOTDIR",
        21 => "EISDIR",
        22 => "EINVAL",
        _ => "EIO",
    }
}

/// Messages for the codes Node reports by name; any other code reads as a generic I/O error.
const MESSAGES: [(&str, &str); 26] = [
    ("EAGAIN", "resource temporarily unavailable"),
    ("EINTR", "interrupted system call"),
    ("ENOMEM", "not enough memory"),
    ("ESPIPE", "invalid seek"),
    ("EPIPE", "broken pipe"),
    ("EMFILE", "too many open files"),
    ("ENFILE", "file table overflow"),
    ("EIO", "i/o error"),
    ("EPERM", "operation not permitted"),
    ("ENOENT", "no such file or directory"),
    ("EBADF", "bad file descriptor"),
    ("EACCES", "permission denied"),
    ("EBUSY", "resource busy or locked"),
    ("EEXIST", "file already exists"),
    ("EXDEV", "cross-device link not permitted"),
    ("ENOTDIR", "not a directory"),
    ("EISDIR", "illegal operation on a directory"),
    ("EINVAL", "invalid argument"),
    ("EFBIG", "file too large"),
    ("ENOSPC", "no space left on device"),
    ("EROFS", "read-only file system"),
    ("EMLINK", "too many links"),
    ("ELOOP", "too many symbolic links encountered"),
    ("ENAMETOOLONG", "name too long"),
    ("ENOTEMPTY", "directory not empty"),
    ("ENOSYS", "function not implemented"),
];

pub(crate) fn strerror(code: &str) -> &'static str {
    MESSAGES
        .iter()
        .find(|(name, _)| *name == code)
        .map_or("I/O error", |(_, message)| message)
}
