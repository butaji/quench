//! The family that answers each operation, and the operation within that family.

use super::Op;

/// The permission operations.
#[derive(Clone, Copy)]
pub(super) enum PermissionOp {
    Access,
    Exists,
    Chmod,
    Fchmod,
    Lchmod,
    Chown,
    Lchown,
    Fchown,
}

/// The metadata operations.
#[derive(Clone, Copy)]
pub(super) enum MetadataOp {
    Utimes,
    Lutimes,
    Futimes,
    Stat,
    Lstat,
    Fstat,
    Statfs,
}

/// The tree operations.
#[derive(Clone, Copy)]
pub(super) enum TreeOp {
    Readdir,
    Mkdir,
    Rmdir,
    Rm,
    Mkdtemp,
    MkdtempDisposable,
    Opendir,
    Glob,
}

/// The path operations.
#[derive(Clone, Copy)]
pub(super) enum PathOp {
    CopyFile,
    Cp,
    Symlink,
    Link,
    Rename,
    Unlink,
    Readlink,
    Realpath,
    RealpathNative,
}

/// The descriptor operations.
#[derive(Clone, Copy)]
pub(super) enum DescriptorOp {
    Truncate,
    Ftruncate,
    Open,
    Close,
    Fsync,
    Fdatasync,
}

/// The transfer operations.
#[derive(Clone, Copy)]
pub(super) enum TransferOp {
    Read,
    Write,
    Readv,
    Writev,
    ReadFile,
    WriteFile,
    AppendFile,
}

/// The family that answers an operation, with the operation as its family sees it.
#[derive(Clone, Copy)]
pub(super) enum Family {
    Permission(PermissionOp),
    Metadata(MetadataOp),
    Tree(TreeOp),
    Path(PathOp),
    Descriptor(DescriptorOp),
    Transfer(TransferOp),
}

impl Op {
    /// The family that answers the operation: exactly one group names every operation.
    pub(super) fn family(self) -> Family {
        self.permission_family()
            .or_else(|| self.metadata_family())
            .or_else(|| self.tree_family())
            .or_else(|| self.path_family())
            .or_else(|| self.descriptor_family())
            .or_else(|| self.transfer_family())
            .expect("every operation belongs to one family")
    }

    fn permission_family(self) -> Option<Family> {
        Some(Family::Permission(match self {
            Self::Access => PermissionOp::Access,
            Self::Exists => PermissionOp::Exists,
            Self::Chmod => PermissionOp::Chmod,
            Self::Fchmod => PermissionOp::Fchmod,
            Self::Lchmod => PermissionOp::Lchmod,
            Self::Chown => PermissionOp::Chown,
            Self::Lchown => PermissionOp::Lchown,
            Self::Fchown => PermissionOp::Fchown,
            _ => return None,
        }))
    }

    fn metadata_family(self) -> Option<Family> {
        Some(Family::Metadata(match self {
            Self::Utimes => MetadataOp::Utimes,
            Self::Lutimes => MetadataOp::Lutimes,
            Self::Futimes => MetadataOp::Futimes,
            Self::Stat => MetadataOp::Stat,
            Self::Lstat => MetadataOp::Lstat,
            Self::Fstat => MetadataOp::Fstat,
            Self::Statfs => MetadataOp::Statfs,
            _ => return None,
        }))
    }

    fn tree_family(self) -> Option<Family> {
        Some(Family::Tree(match self {
            Self::Readdir => TreeOp::Readdir,
            Self::Mkdir => TreeOp::Mkdir,
            Self::Rmdir => TreeOp::Rmdir,
            Self::Rm => TreeOp::Rm,
            Self::Mkdtemp => TreeOp::Mkdtemp,
            Self::MkdtempDisposable => TreeOp::MkdtempDisposable,
            Self::Opendir => TreeOp::Opendir,
            Self::Glob => TreeOp::Glob,
            _ => return None,
        }))
    }

    fn path_family(self) -> Option<Family> {
        Some(Family::Path(match self {
            Self::CopyFile => PathOp::CopyFile,
            Self::Cp => PathOp::Cp,
            Self::Symlink => PathOp::Symlink,
            Self::Link => PathOp::Link,
            Self::Rename => PathOp::Rename,
            Self::Unlink => PathOp::Unlink,
            Self::Readlink => PathOp::Readlink,
            Self::Realpath => PathOp::Realpath,
            Self::RealpathNative => PathOp::RealpathNative,
            _ => return None,
        }))
    }

    fn descriptor_family(self) -> Option<Family> {
        Some(Family::Descriptor(match self {
            Self::Truncate => DescriptorOp::Truncate,
            Self::Ftruncate => DescriptorOp::Ftruncate,
            Self::Open => DescriptorOp::Open,
            Self::Close => DescriptorOp::Close,
            Self::Fsync => DescriptorOp::Fsync,
            Self::Fdatasync => DescriptorOp::Fdatasync,
            _ => return None,
        }))
    }

    fn transfer_family(self) -> Option<Family> {
        Some(Family::Transfer(match self {
            Self::Read => TransferOp::Read,
            Self::Write => TransferOp::Write,
            Self::Readv => TransferOp::Readv,
            Self::Writev => TransferOp::Writev,
            Self::ReadFile => TransferOp::ReadFile,
            Self::WriteFile => TransferOp::WriteFile,
            Self::AppendFile => TransferOp::AppendFile,
            _ => return None,
        }))
    }
}
