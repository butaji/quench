//! Runtime-neutral Node filesystem error data shared by both VM adapters.

use crate::modules::fs_error_codes::IoFailure;

pub(crate) struct FsErrorDetails {
    pub code: &'static str,
    pub errno: i32,
    pub syscall: String,
    pub path: Option<String>,
    pub message: String,
}

pub(crate) fn error_details(
    syscall: &str,
    path: Option<&str>,
    error: &std::io::Error,
) -> FsErrorDetails {
    let failure = IoFailure::from_io(error);
    let message = match path {
        Some(path) => failure.message(&format!("{syscall} '{path}'")),
        None => failure.message(syscall),
    };
    FsErrorDetails {
        code: failure.code,
        errno: failure.errno,
        syscall: syscall.to_owned(),
        path: path.map(str::to_owned),
        message,
    }
}
