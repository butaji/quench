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
mod family;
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
use family::{DescriptorOp, Family, MetadataOp, PathOp, PermissionOp, TransferOp, TreeOp};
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
        match self.family() {
            Family::Permission(op) => Self::permission_call(c, op, args, flavor),
            Family::Metadata(op) => Self::metadata_call(c, op, args, flavor),
            Family::Tree(op) => Self::tree_call(c, op, args, flavor),
            Family::Path(op) => Self::path_call(c, op, args, flavor),
            Family::Descriptor(op) => Self::descriptor_call(c, op, args),
            Family::Transfer(op) => Self::transfer_call(c, op, given, args, flavor),
        }
    }

    /// Permissions and existence: `access`, `chmod` and `chown` in their path, descriptor and
    /// callback forms.
    fn permission_call(
        c: &mut Context<'_>,
        op: PermissionOp,
        args: &[RootId],
        flavor: Flavor,
    ) -> Call {
        match op {
            PermissionOp::Access => attributes::access(c, args),
            PermissionOp::Exists => super::stats::exists(c, args, flavor),
            PermissionOp::Chmod => attributes::chmod(c, args),
            PermissionOp::Fchmod => attributes::fchmod(c, args),
            PermissionOp::Lchmod => Err(failure::plain(
                c,
                crate::modules::codes::METHOD_NOT_IMPLEMENTED,
                "The lchmod() method is not implemented",
                false,
            )),
            PermissionOp::Chown => attributes::chown(c, args, Some(Follow::Yes)),
            PermissionOp::Lchown => attributes::chown(c, args, Some(Follow::No)),
            PermissionOp::Fchown => attributes::chown(c, args, None),
        }
    }

    /// Timestamps and stat: `utimes`, `stat`, `fstat` and `statfs`.
    fn metadata_call(c: &mut Context<'_>, op: MetadataOp, args: &[RootId], flavor: Flavor) -> Call {
        match op {
            MetadataOp::Utimes => attributes::utimes(c, args, Some(Follow::Yes)),
            MetadataOp::Lutimes => attributes::utimes(c, args, Some(Follow::No)),
            MetadataOp::Futimes => attributes::utimes(c, args, None),
            MetadataOp::Stat => inspect::stat(c, args, Follow::Yes, flavor),
            MetadataOp::Lstat => inspect::stat(c, args, Follow::No, flavor),
            MetadataOp::Fstat => inspect::fstat(c, args),
            MetadataOp::Statfs => inspect::statfs(c, args),
        }
    }

    /// Directories and temporary directories: listing, making, removing and their promises.
    fn tree_call(c: &mut Context<'_>, op: TreeOp, args: &[RootId], flavor: Flavor) -> Call {
        match op {
            TreeOp::Readdir => directory::readdir(c, args),
            TreeOp::Mkdir => directory::mkdir(c, args),
            TreeOp::Rmdir => directory::rmdir(c, args),
            TreeOp::Rm => directory::rm(c, args),
            TreeOp::Mkdtemp => temporary::mkdtemp(c, args),
            TreeOp::MkdtempDisposable => temporary::mkdtemp_disposable(c, args, flavor),
            TreeOp::Opendir => super::dir::opendir(c, args),
            TreeOp::Glob => super::glob::glob(c, args),
        }
    }

    /// Paths that name paths: copies, links, renames, symbolic links and `realpath`.
    fn path_call(c: &mut Context<'_>, op: PathOp, args: &[RootId], flavor: Flavor) -> Call {
        match op {
            PathOp::CopyFile => links::copy_file(c, args),
            PathOp::Cp => super::copy::cp(c, args, flavor == Flavor::Sync),
            PathOp::Symlink => links::symlink(c, args),
            PathOp::Link => links::link(c, args),
            PathOp::Rename => links::rename(c, args),
            PathOp::Unlink => links::unlink(c, args),
            PathOp::Readlink => links::readlink(c, args),
            PathOp::Realpath => links::realpath(c, args, false),
            PathOp::RealpathNative => links::realpath(c, args, true),
        }
    }

    /// Descriptors: opening, closing, resizing and syncing them.
    fn descriptor_call(c: &mut Context<'_>, op: DescriptorOp, args: &[RootId]) -> Call {
        match op {
            DescriptorOp::Truncate => descriptors::truncate(c, args),
            DescriptorOp::Ftruncate => descriptors::ftruncate(c, args),
            DescriptorOp::Open => descriptors::open(c, args),
            DescriptorOp::Close => descriptors::close(c, args),
            DescriptorOp::Fsync => descriptors::sync(c, args, false),
            DescriptorOp::Fdatasync => descriptors::sync(c, args, true),
        }
    }

    /// Transfers: reads, writes, vectored transfers and whole-file operations.
    fn transfer_call(
        c: &mut Context<'_>,
        op: TransferOp,
        given: &[RootId],
        args: &[RootId],
        flavor: Flavor,
    ) -> Call {
        match op {
            TransferOp::Read => reading::read(c, args, given.len(), flavor),
            TransferOp::Write => writing::write(c, args, flavor),
            TransferOp::Readv => vectored::vector(c, args, Transfer::Readv),
            TransferOp::Writev => vectored::vector(c, args, Transfer::Writev),
            TransferOp::ReadFile => file::read_file(c, args, flavor),
            TransferOp::WriteFile => file::write_file(c, args, false),
            TransferOp::AppendFile => file::write_file(c, args, true),
        }
    }
}
