//! The operations of `fs`: each validates its arguments as Node's library does, then does
//! its work on the host and reports a reply or the error the work failed with. The sync,
//! callback and promise APIs (`api`) are projections of these.

use super::api::{Call, Flavor, Reply, Transfer};
use super::args::{self, Encoding, FsPath, UTF8};
use super::failure::{self, Coded, Syscall};
use super::offload::Started;
use crate::modules::js::{
    call_method, captures, closure, get, is_nullish, is_undefined, put, Context, Outcome,
};
use quench_runtime::{RootId, RootedError};
use std::ffi::CString;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The default creation modes of files and directories.
const DEFAULT_FILE_MODE: u32 = 0o666;
pub(crate) const DEFAULT_DIRECTORY_MODE: u32 = 0o777;
/// `kMaxUserId`: the largest uid and gid, `2 ** 32 - 1`.
const MAX_USER_ID: f64 = u32::MAX as f64;
/// The bounds of `access` modes (`F_OK` to `R_OK | W_OK | X_OK`) and `copyFile` modes
/// (none to every `COPYFILE_*` flag).
const MAX_ACCESS_MODE: i32 = libc::R_OK | libc::W_OK | libc::X_OK;
pub(crate) const MAX_COPY_MODE: i32 = super::UV_FS_COPYFILE_EXCL
    | super::UV_FS_COPYFILE_FICLONE
    | super::UV_FS_COPYFILE_FICLONE_FORCE;
/// `kIoMaxLength`: the largest file `readFile` reads, 2 GiB.
pub(crate) const MAX_READ_FILE_BYTES: u64 = 1 << 31;
/// The buffer `fs.read(fd, callback)` and `filehandle.read()` allocate, 16 KiB.
const DEFAULT_READ_BUFFER: usize = 16 * 1024;
/// The position meaning "the descriptor's current offset".
const CURRENT_POSITION: f64 = -1.0;
/// The most positional arguments an operation reads.
const MAX_PARAMETERS: usize = 5;
/// The random suffix `mkdtemp(3)` replaces.
const TEMPORARY_SUFFIX: &str = "XXXXXX";
/// The prefix ending whose treatment differs between platforms' `mkdtemp`.
const PLATFORM_DEPENDENT_TEMPLATE: char = 'X';

/// The index of a call's third argument.
const THIRD: usize = 2;
/// The index of a call's fourth argument.
const FOURTH: usize = 3;
/// The index of a call's fifth argument.
const FIFTH: usize = 4;

#[path = "ops/attributes.rs"]
mod attributes;
#[path = "ops/descriptors.rs"]
mod descriptors;
#[path = "ops/directory.rs"]
mod directory;
#[path = "ops/file.rs"]
mod file;
#[path = "ops/inspect.rs"]
mod inspect;
#[path = "ops/links.rs"]
mod links;
#[path = "ops/reading.rs"]
mod reading;
#[path = "ops/reply.rs"]
mod reply;
#[path = "ops/temporary.rs"]
mod temporary;
#[path = "ops/transfer.rs"]
mod transfer;
#[path = "ops/vectored.rs"]
mod vectored;
#[path = "ops/writing.rs"]
mod writing;

pub(crate) use descriptors::close_descriptor;
pub(crate) use directory::{join_shown, list_directory, make_directories};
pub(crate) use file::{abortable, file_argument, read_opened, read_value, write_whole};
pub(crate) use inspect::metadata;
pub(crate) use links::copy_file_contents;
pub(crate) use reply::{c_path, valid_mode};
pub(crate) use temporary::remove_temporary;

/// Every operation `fs` exposes through its sync, callback and promise APIs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Access,
    Exists,
    Chmod,
    Fchmod,
    Lchmod,
    Chown,
    Fchown,
    Lchown,
    Utimes,
    Futimes,
    Lutimes,
    Stat,
    Fstat,
    Lstat,
    Statfs,
    Readdir,
    Mkdir,
    Rmdir,
    Rm,
    Mkdtemp,
    MkdtempDisposable,
    CopyFile,
    Cp,
    Symlink,
    Link,
    Rename,
    Unlink,
    Readlink,
    Realpath,
    RealpathNative,
    Truncate,
    Ftruncate,
    Open,
    Close,
    Read,
    Write,
    Readv,
    Writev,
    Fsync,
    Fdatasync,
    ReadFile,
    WriteFile,
    AppendFile,
    Opendir,
    Glob,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Follow {
    Yes,
    No,
}

/// `Op::parameters` of every operation, in `Op::ALL`'s order.
const CALLBACK_PARAMETERS: [(usize, usize); 45] = [
    (1, 2),
    (1, 1),
    (2, 2),
    (2, 2),
    (2, 2),
    (3, 3),
    (3, 3),
    (3, 3),
    (3, 3),
    (3, 3),
    (3, 3),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (2, 3),
    (2, 3),
    (2, 3),
    (2, 2),
    (2, 2),
    (1, 1),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 2),
    (1, 3),
    (1, 1),
    (1, 5),
    (2, 5),
    (2, 3),
    (2, 3),
    (1, 1),
    (1, 1),
    (1, 2),
    (2, 3),
    (2, 3),
    (1, 2),
    (1, 2),
];

/// The arguments an operation reads, padded with `undefined` to its positional maximum.
fn pad_arguments(c: &mut Context<'_>, given: &[RootId]) -> Vec<RootId> {
    let mut padded = given.to_vec();
    padded.resize(given.len().max(MAX_PARAMETERS), c.undefined());
    padded
}

impl Op {
    pub(crate) const ALL: [Self; 45] = [
        Self::Access,
        Self::Exists,
        Self::Chmod,
        Self::Fchmod,
        Self::Lchmod,
        Self::Chown,
        Self::Fchown,
        Self::Lchown,
        Self::Utimes,
        Self::Futimes,
        Self::Lutimes,
        Self::Stat,
        Self::Fstat,
        Self::Lstat,
        Self::Statfs,
        Self::Readdir,
        Self::Mkdir,
        Self::Rmdir,
        Self::Rm,
        Self::Mkdtemp,
        Self::MkdtempDisposable,
        Self::CopyFile,
        Self::Cp,
        Self::Symlink,
        Self::Link,
        Self::Rename,
        Self::Unlink,
        Self::Readlink,
        Self::Realpath,
        Self::RealpathNative,
        Self::Truncate,
        Self::Ftruncate,
        Self::Open,
        Self::Close,
        Self::Read,
        Self::Write,
        Self::Readv,
        Self::Writev,
        Self::Fsync,
        Self::Fdatasync,
        Self::ReadFile,
        Self::WriteFile,
        Self::AppendFile,
        Self::Opendir,
        Self::Glob,
    ];

    /// The callback API's positional parameters: how many come before the earliest the
    /// callback may take the place of, and how many there are.
    pub(crate) fn parameters(self) -> (usize, usize) {
        CALLBACK_PARAMETERS[self as usize]
    }

    /// `Op::start`: a deferred `readFile` may yield a read for a native worker; every other
    /// call settles now, as `Op::call` gives it.
    pub(crate) fn start(
        self,
        c: &mut Context<'_>,
        given: &[RootId],
        flavor: Flavor,
    ) -> Result<Started, RootedError> {
        if self != Self::ReadFile {
            return Ok(Started::Now(self.call(c, given, flavor)?));
        }
        let args = pad_arguments(c, given);
        file::read_file_start(c, &args, flavor)
    }

    /// `Op::call`: the family that owns the operation does it.
    pub(crate) fn call(self, c: &mut Context<'_>, given: &[RootId], flavor: Flavor) -> Call {
        let padded = pad_arguments(c, given);
        let args = &padded[..];
        if let Some(call) = self.permission_call(c, args, flavor) {
            return call;
        }
        if let Some(call) = self.metadata_call(c, args, flavor) {
            return call;
        }
        if let Some(call) = self.tree_call(c, args, flavor) {
            return call;
        }
        if let Some(call) = self.path_call(c, args, flavor) {
            return call;
        }
        if let Some(call) = self.descriptor_call(c, args) {
            return call;
        }
        match self.transfer_call(c, given, args, flavor) {
            Some(call) => call,
            None => unreachable!("every operation belongs to a family"),
        }
    }

    /// Permissions and existence: `access`, `chmod` and `chown` in their path, descriptor and
    /// callback forms.
    fn permission_call(self, c: &mut Context<'_>, args: &[RootId], flavor: Flavor) -> Option<Call> {
        Some(match self {
            Self::Access => attributes::access(c, args),
            Self::Exists => super::stats::exists(c, args, flavor),
            Self::Chmod => attributes::chmod(c, args),
            Self::Fchmod => attributes::fchmod(c, args),
            Self::Lchmod => Err(failure::plain(
                c,
                crate::modules::codes::METHOD_NOT_IMPLEMENTED,
                "The lchmod() method is not implemented",
                false,
            )),
            Self::Chown => attributes::chown(c, args, Some(Follow::Yes)),
            Self::Lchown => attributes::chown(c, args, Some(Follow::No)),
            Self::Fchown => attributes::chown(c, args, None),
            Self::Utimes
            | Self::Futimes
            | Self::Lutimes
            | Self::Stat
            | Self::Fstat
            | Self::Lstat
            | Self::Statfs
            | Self::Readdir
            | Self::Mkdir
            | Self::Rmdir
            | Self::Rm
            | Self::Mkdtemp
            | Self::MkdtempDisposable
            | Self::CopyFile
            | Self::Cp
            | Self::Symlink
            | Self::Link
            | Self::Rename
            | Self::Unlink
            | Self::Readlink
            | Self::Realpath
            | Self::RealpathNative
            | Self::Truncate
            | Self::Ftruncate
            | Self::Open
            | Self::Close
            | Self::Read
            | Self::Write
            | Self::Readv
            | Self::Writev
            | Self::Fsync
            | Self::Fdatasync
            | Self::ReadFile
            | Self::WriteFile
            | Self::AppendFile
            | Self::Opendir
            | Self::Glob => return None,
        })
    }

    /// Timestamps and stat: `utimes`, `stat`, `fstat` and `statfs`.
    fn metadata_call(self, c: &mut Context<'_>, args: &[RootId], flavor: Flavor) -> Option<Call> {
        Some(match self {
            Self::Utimes => attributes::utimes(c, args, Some(Follow::Yes)),
            Self::Lutimes => attributes::utimes(c, args, Some(Follow::No)),
            Self::Futimes => attributes::utimes(c, args, None),
            Self::Stat => inspect::stat(c, args, Follow::Yes, flavor),
            Self::Lstat => inspect::stat(c, args, Follow::No, flavor),
            Self::Fstat => inspect::fstat(c, args),
            Self::Statfs => inspect::statfs(c, args),
            Self::Access
            | Self::Exists
            | Self::Chmod
            | Self::Fchmod
            | Self::Lchmod
            | Self::Chown
            | Self::Fchown
            | Self::Lchown
            | Self::Readdir
            | Self::Mkdir
            | Self::Rmdir
            | Self::Rm
            | Self::Mkdtemp
            | Self::MkdtempDisposable
            | Self::CopyFile
            | Self::Cp
            | Self::Symlink
            | Self::Link
            | Self::Rename
            | Self::Unlink
            | Self::Readlink
            | Self::Realpath
            | Self::RealpathNative
            | Self::Truncate
            | Self::Ftruncate
            | Self::Open
            | Self::Close
            | Self::Read
            | Self::Write
            | Self::Readv
            | Self::Writev
            | Self::Fsync
            | Self::Fdatasync
            | Self::ReadFile
            | Self::WriteFile
            | Self::AppendFile
            | Self::Opendir
            | Self::Glob => return None,
        })
    }

    /// Directories and temporary directories: listing, making, removing and their promises.
    fn tree_call(self, c: &mut Context<'_>, args: &[RootId], flavor: Flavor) -> Option<Call> {
        Some(match self {
            Self::Readdir => directory::readdir(c, args),
            Self::Mkdir => directory::mkdir(c, args),
            Self::Rmdir => directory::rmdir(c, args),
            Self::Rm => directory::rm(c, args),
            Self::Mkdtemp => temporary::mkdtemp(c, args),
            Self::MkdtempDisposable => temporary::mkdtemp_disposable(c, args, flavor),
            Self::Opendir => super::dir::opendir(c, args),
            Self::Glob => super::glob::glob(c, args),
            Self::Access
            | Self::Exists
            | Self::Chmod
            | Self::Fchmod
            | Self::Lchmod
            | Self::Chown
            | Self::Fchown
            | Self::Lchown
            | Self::Utimes
            | Self::Futimes
            | Self::Lutimes
            | Self::Stat
            | Self::Fstat
            | Self::Lstat
            | Self::Statfs
            | Self::CopyFile
            | Self::Cp
            | Self::Symlink
            | Self::Link
            | Self::Rename
            | Self::Unlink
            | Self::Readlink
            | Self::Realpath
            | Self::RealpathNative
            | Self::Truncate
            | Self::Ftruncate
            | Self::Open
            | Self::Close
            | Self::Read
            | Self::Write
            | Self::Readv
            | Self::Writev
            | Self::Fsync
            | Self::Fdatasync
            | Self::ReadFile
            | Self::WriteFile
            | Self::AppendFile => return None,
        })
    }

    /// Paths that name paths: copies, links, renames, symbolic links and `realpath`.
    fn path_call(self, c: &mut Context<'_>, args: &[RootId], flavor: Flavor) -> Option<Call> {
        Some(match self {
            Self::CopyFile => links::copy_file(c, args),
            Self::Cp => super::copy::cp(c, args, flavor == Flavor::Sync),
            Self::Symlink => links::symlink(c, args),
            Self::Link => links::link(c, args, Op::Link),
            Self::Rename => links::link(c, args, Op::Rename),
            Self::Unlink => links::unlink(c, args),
            Self::Readlink => links::readlink(c, args),
            Self::Realpath => links::realpath(c, args, false),
            Self::RealpathNative => links::realpath(c, args, true),
            Self::Access
            | Self::Exists
            | Self::Chmod
            | Self::Fchmod
            | Self::Lchmod
            | Self::Chown
            | Self::Fchown
            | Self::Lchown
            | Self::Utimes
            | Self::Futimes
            | Self::Lutimes
            | Self::Stat
            | Self::Fstat
            | Self::Lstat
            | Self::Statfs
            | Self::Readdir
            | Self::Mkdir
            | Self::Rmdir
            | Self::Rm
            | Self::Mkdtemp
            | Self::MkdtempDisposable
            | Self::Truncate
            | Self::Ftruncate
            | Self::Open
            | Self::Close
            | Self::Read
            | Self::Write
            | Self::Readv
            | Self::Writev
            | Self::Fsync
            | Self::Fdatasync
            | Self::ReadFile
            | Self::WriteFile
            | Self::AppendFile
            | Self::Opendir
            | Self::Glob => return None,
        })
    }

    /// Descriptors: opening, closing, resizing and syncing them.
    fn descriptor_call(self, c: &mut Context<'_>, args: &[RootId]) -> Option<Call> {
        Some(match self {
            Self::Truncate => descriptors::truncate(c, args),
            Self::Ftruncate => descriptors::ftruncate(c, args),
            Self::Open => descriptors::open(c, args),
            Self::Close => descriptors::close(c, args),
            Self::Fsync => descriptors::sync(c, args, false),
            Self::Fdatasync => descriptors::sync(c, args, true),
            Self::Access
            | Self::Exists
            | Self::Chmod
            | Self::Fchmod
            | Self::Lchmod
            | Self::Chown
            | Self::Fchown
            | Self::Lchown
            | Self::Utimes
            | Self::Futimes
            | Self::Lutimes
            | Self::Stat
            | Self::Fstat
            | Self::Lstat
            | Self::Statfs
            | Self::Readdir
            | Self::Mkdir
            | Self::Rmdir
            | Self::Rm
            | Self::Mkdtemp
            | Self::MkdtempDisposable
            | Self::CopyFile
            | Self::Cp
            | Self::Symlink
            | Self::Link
            | Self::Rename
            | Self::Unlink
            | Self::Readlink
            | Self::Realpath
            | Self::RealpathNative
            | Self::Read
            | Self::Write
            | Self::Readv
            | Self::Writev
            | Self::ReadFile
            | Self::WriteFile
            | Self::AppendFile
            | Self::Opendir
            | Self::Glob => return None,
        })
    }

    /// Transfers: reads, writes, vectored transfers and whole-file operations.
    fn transfer_call(
        self,
        c: &mut Context<'_>,
        given: &[RootId],
        args: &[RootId],
        flavor: Flavor,
    ) -> Option<Call> {
        Some(match self {
            Self::Read => reading::read(c, args, given.len(), flavor),
            Self::Write => writing::write(c, args, flavor),
            Self::Readv => vectored::vector(c, args, Transfer::Readv),
            Self::Writev => vectored::vector(c, args, Transfer::Writev),
            Self::ReadFile => file::read_file(c, args, flavor),
            Self::WriteFile => file::write_file(c, args, false),
            Self::AppendFile => file::write_file(c, args, true),
            Self::Access
            | Self::Exists
            | Self::Chmod
            | Self::Fchmod
            | Self::Lchmod
            | Self::Chown
            | Self::Fchown
            | Self::Lchown
            | Self::Utimes
            | Self::Futimes
            | Self::Lutimes
            | Self::Stat
            | Self::Fstat
            | Self::Lstat
            | Self::Statfs
            | Self::Readdir
            | Self::Mkdir
            | Self::Rmdir
            | Self::Rm
            | Self::Mkdtemp
            | Self::MkdtempDisposable
            | Self::CopyFile
            | Self::Cp
            | Self::Symlink
            | Self::Link
            | Self::Rename
            | Self::Unlink
            | Self::Readlink
            | Self::Realpath
            | Self::RealpathNative
            | Self::Truncate
            | Self::Ftruncate
            | Self::Open
            | Self::Close
            | Self::Fsync
            | Self::Fdatasync
            | Self::Opendir
            | Self::Glob => return None,
        })
    }
}
