//! The conditions `fs.cp` refuses, each with the code, message and path its binding or its
//! library reports.

use super::*;
use crate::modules::codes;
use crate::modules::node_errors_shared_vm::codes::Code;

/// The conditions a copy refuses, each reported in the binding's or the library's form.
#[derive(Clone, Copy)]
pub(super) enum Refusal {
    Same,
    DirectoryToNonDirectory,
    NonDirectoryToDirectory,
    Subdirectory,
    Directory,
    Socket,
    Fifo,
    Unknown,
}

/// `path` with a trailing separator, as the binding prints a directory.
fn directory_text(path: &str) -> String {
    if path.ends_with('/') {
        path.to_owned()
    } else {
        format!("{path}/")
    }
}

/// What a refusal reports in each form: the code `cpSync` reports and the kind `cp` reports.
struct Row {
    binding_code: Code,
    library_kind: Coded,
}

/// The table of refusals: both forms derive their code from its row.
fn row(refusal: Refusal) -> Row {
    let (binding_code, library_kind) = match refusal {
        Refusal::Same | Refusal::Subdirectory => (codes::FS_CP_EINVAL, Coded::CopyInvalid),
        Refusal::DirectoryToNonDirectory => (
            codes::FS_CP_DIR_TO_NON_DIR,
            Coded::CopyDirectoryToNonDirectory,
        ),
        Refusal::NonDirectoryToDirectory => (
            codes::FS_CP_NON_DIR_TO_DIR,
            Coded::CopyNonDirectoryToDirectory,
        ),
        Refusal::Directory => (codes::FS_EISDIR, Coded::IsDirectory),
        Refusal::Socket => (codes::FS_CP_SOCKET, Coded::CopySocket),
        Refusal::Fifo => (codes::FS_CP_FIFO_PIPE, Coded::CopyFifo),
        Refusal::Unknown => (codes::FS_CP_UNKNOWN, Coded::CopyUnknown),
    };
    Row {
        binding_code,
        library_kind,
    }
}

/// The error code `cpSync` reports for a refusal, with its message.
pub(super) fn binding_error(refusal: Refusal, source: &str, destination: &str) -> (Code, String) {
    (
        row(refusal).binding_code,
        binding_message(refusal, source, destination),
    )
}

fn binding_message(refusal: Refusal, source: &str, destination: &str) -> String {
    match refusal {
        Refusal::Same => format!("src and dest cannot be the same {destination}"),
        Refusal::DirectoryToNonDirectory => {
            format!("Cannot overwrite non-directory {destination} with directory {source}")
        }
        Refusal::NonDirectoryToDirectory => {
            format!("Cannot overwrite directory {destination} with non-directory {source}")
        }
        Refusal::Subdirectory => format!(
            "Cannot copy {} to a subdirectory of self {destination}",
            directory_text(source)
        ),
        Refusal::Directory => format!(
            "Recursive option not enabled, cannot copy a directory: {}",
            directory_text(source)
        ),
        Refusal::Socket => format!("Cannot copy a socket file: {destination}"),
        Refusal::Fifo => format!("Cannot copy a FIFO pipe: {destination}"),
        Refusal::Unknown => format!("Cannot copy an unknown file type: {destination}"),
    }
}

/// The library's error kind, message and the path it names.
pub(super) fn library_error<'a>(
    refusal: Refusal,
    source: &'a str,
    destination: &'a str,
) -> (Coded, String, &'a str) {
    let path = match refusal {
        Refusal::Directory => source,
        Refusal::Same
        | Refusal::DirectoryToNonDirectory
        | Refusal::NonDirectoryToDirectory
        | Refusal::Subdirectory
        | Refusal::Socket
        | Refusal::Fifo
        | Refusal::Unknown => destination,
    };
    (
        row(refusal).library_kind,
        library_message(refusal, source, destination),
        path,
    )
}

fn library_message(refusal: Refusal, source: &str, destination: &str) -> String {
    match refusal {
        Refusal::Same => "src and dest cannot be the same".to_owned(),
        Refusal::DirectoryToNonDirectory => {
            format!("cannot overwrite non-directory {destination} with directory {source}")
        }
        Refusal::NonDirectoryToDirectory => {
            format!("cannot overwrite directory {destination} with non-directory {source}")
        }
        Refusal::Subdirectory => {
            format!("cannot copy {source} to a subdirectory of self {destination}")
        }
        Refusal::Directory => format!("{source} is a directory (not copied)"),
        Refusal::Socket => format!("cannot copy a socket file: {destination}"),
        Refusal::Fifo => format!("cannot copy a FIFO pipe: {destination}"),
        Refusal::Unknown => format!("cannot copy an unknown file type: {destination}"),
    }
}
