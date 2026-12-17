use super::util_system_error_shared_vm::{system_error_entry, UV_ERRORS};

/// Node/libuv-style code and negative errno for an I/O error.
pub(crate) fn code_for(error: &std::io::Error) -> (&'static str, i32) {
    if let Some(raw) = error.raw_os_error() {
        let code = system_error_entry(-f64::from(raw)).map_or("EIO", |(code, _)| code);
        return (code, -raw);
    }
    use std::io::ErrorKind::*;
    match error.kind() {
        NotFound => ("ENOENT", -libc::ENOENT),
        PermissionDenied => ("EACCES", -libc::EACCES),
        AlreadyExists => ("EEXIST", -libc::EEXIST),
        _ => ("EIO", -libc::EIO),
    }
}

/// The libuv message for a code; a name libuv does not define reads as a generic I/O error.
pub(crate) fn strerror(code: &str) -> &'static str {
    UV_ERRORS
        .iter()
        .find(|row| row.1 == code)
        .map_or("I/O error", |row| row.2)
}

/// A failed I/O call as Node words it: `<CODE>: <strerror>` heads each message.
pub(crate) struct IoFailure {
    pub(crate) code: &'static str,
    pub(crate) errno: i32,
    head: String,
}

impl IoFailure {
    pub(crate) fn from_io(error: &std::io::Error) -> Self {
        let (code, errno) = code_for(error);
        Self {
            code,
            errno,
            head: format!("{code}: {}", strerror(code)),
        }
    }

    /// The full message: the head, then the call's own tail (path, syscall, destination).
    pub(crate) fn message(&self, tail: &str) -> String {
        format!("{}, {tail}", self.head)
    }
}
