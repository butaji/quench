//! `fs.cp` and `fs.cpSync` (`internal/fs/cp/*`): a recursive copy whose checks the sync
//! API reports as Node's binding does and the asynchronous APIs as its library does.

use super::api::{Call, Reply};
use super::args::{self, FsPath};
use super::failure::{self, Coded, Syscall};
use crate::modules::js::{get, is_undefined, node_state, Context, THIRD_ARGUMENT};
use quench_runtime::{PromiseSnapshot, RootId, RootedError};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[path = "copy/refusal.rs"]
mod refusal;

use crate::modules::node_errors_shared_vm::{ensure, ensure_built};
use refusal::Refusal;

/// `cp`'s validated options (`validateCpOptions`).
#[derive(Clone, Copy)]
struct Options {
    dereference: bool,
    error_on_exist: bool,
    force: bool,
    preserve_timestamps: bool,
    recursive: bool,
    verbatim_symlinks: bool,
    mode: i32,
    filter: Option<RootId>,
    /// Whether errors take the binding's form (`cpSync`) or the library's (`cp`).
    sync: bool,
}

fn options(c: &mut Context<'_>, value: RootId, sync: bool) -> Result<Options, RootedError> {
    let mut options = Options {
        dereference: false,
        error_on_exist: false,
        force: true,
        preserve_timestamps: false,
        recursive: false,
        verbatim_symlinks: false,
        mode: 0,
        filter: None,
        sync,
    };
    if is_undefined(c, value) {
        return Ok(options);
    }
    ensure_built(
        !(!c.is_object_rooted(value)? || c.is_array_rooted(value)?),
        || crate::modules::util_shared_vm::argument_type_error(c, value, "options", "Object"),
    )?;
    for (name, field) in [
        ("dereference", &mut options.dereference),
        ("errorOnExist", &mut options.error_on_exist),
        ("force", &mut options.force),
        ("preserveTimestamps", &mut options.preserve_timestamps),
        ("recursive", &mut options.recursive),
        ("verbatimSymlinks", &mut options.verbatim_symlinks),
    ] {
        *field = args::boolean_option(c, value, name, *field)?;
    }
    let mode = get(c, value, "mode")?;
    options.mode = super::ops::valid_mode(c, mode, super::ops::MAX_COPY_MODE, 0)?;
    reject_dereference_with_verbatim(c, &options)?;
    let filter = get(c, value, "filter")?;
    if !is_undefined(c, filter) {
        options.filter = Some(args::function(c, filter, "options.filter")?);
    }
    Ok(options)
}

/// `dereference` and `verbatimSymlinks` are mutually exclusive.
fn reject_dereference_with_verbatim(
    c: &mut Context<'_>,
    options: &Options,
) -> Result<(), RootedError> {
    if options.dereference && options.verbatim_symlinks {
        let error = c.type_error_rooted(
            "The 'dereference' and 'verbatimSymlinks' options are mutually exclusive",
        )?;
        crate::modules::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::INCOMPATIBLE_OPTION_PAIR,
        )?;
        return Err(c.throw(error));
    }
    Ok(())
}

pub(crate) fn cp(c: &mut Context<'_>, call_args: &[RootId], sync: bool) -> Call {
    let options = options(c, call_args[THIRD_ARGUMENT], sync)?;
    let source = args::path(c, call_args[0], "src")?;
    let destination = args::path(c, call_args[1], "dest")?;
    let copy = Copy { options };
    Ok(copy
        .entry(c, &source, &destination)
        .map(|()| Reply::Value(c.undefined())))
}

struct Copy {
    options: Options,
}

impl Copy {
    fn refuse(
        &self,
        c: &mut Context<'_>,
        refusal: Refusal,
        source: &str,
        destination: &str,
    ) -> RootedError {
        if self.options.sync {
            let (code, message) = refusal::binding_error(refusal, source, destination);
            return failure::plain(c, code, &message, false);
        }
        let (kind, message, path) = refusal::library_error(refusal, source, destination);
        failure::coded(c, kind, &message, "cp", path)
    }

    fn metadata(&self, path: &Path) -> std::io::Result<std::fs::Metadata> {
        super::ops::metadata(path, self.options.dereference)
    }

    /// `opts.filter(src, dest)`, whose settled value a promise stands for.
    fn admits(
        &self,
        c: &mut Context<'_>,
        source: &str,
        destination: &str,
    ) -> Result<bool, RootedError> {
        let Some(filter) = self.options.filter else {
            return Ok(true);
        };
        let source = c.string_rooted(source);
        let destination = c.string_rooted(destination);
        let undefined = c.undefined();
        let verdict = c.call_rooted(filter, undefined, &[source, destination])?;
        if c.is_promise_rooted(verdict)? {
            if self.options.sync {
                let error = c.type_error_rooted("Expected a boolean to be returned from the \"filter\" function but got an instance of Promise.")?;
                crate::modules::node_errors_shared_vm::decorate_type_error(
                    c,
                    error,
                    crate::modules::codes::INVALID_RETURN_VALUE,
                )?;
                return Err(c.throw(error));
            }
            if let Some(PromiseSnapshot::Fulfilled(value)) = c.promise_snapshot_rooted(verdict)? {
                return c.truthy_rooted(value);
            }
        }
        c.truthy_rooted(verdict)
    }

    fn entry(
        &self,
        c: &mut Context<'_>,
        source: &FsPath,
        destination: &FsPath,
    ) -> Result<(), RootedError> {
        if !self.admits(c, &source.shown, &destination.shown)? {
            return Ok(());
        }
        self.check(c, source, destination)?;
        if let Some(parent) = destination.io.parent() {
            if !parent.exists() {
                let made = super::ops::make_directories(parent, super::ops::DEFAULT_DIRECTORY_MODE);
                failure::check(c, made, Syscall::at("mkdir", &parent.to_string_lossy()))?;
            }
        }
        self.copy(c, source, destination)
    }

    /// `cpSyncCheckPaths` / `checkPaths`.
    fn check(
        &self,
        c: &mut Context<'_>,
        source: &FsPath,
        destination: &FsPath,
    ) -> Result<(), RootedError> {
        let syscall = if self.options.dereference {
            "stat"
        } else {
            "lstat"
        };
        let source_metadata = self.metadata(&source.io);
        let source_metadata =
            failure::check(c, source_metadata, Syscall::at(syscall, &source.shown))?;
        let source_directory = source_metadata.is_dir();
        if let Ok(destination_metadata) = self.metadata(&destination.io) {
            self.check_existing(
                c,
                source,
                destination,
                &source_metadata,
                &destination_metadata,
            )?;
        }
        if source_directory && is_subdirectory(&source.io, &destination.io) {
            return Err(self.refuse(c, Refusal::Subdirectory, &source.shown, &destination.shown));
        }
        if source_directory && !self.options.recursive {
            return Err(self.refuse(c, Refusal::Directory, &source.shown, &destination.shown));
        }
        Ok(())
    }

    /// The refusals an existing destination causes: the same file, or a file and a directory
    /// swapped.
    fn check_existing(
        &self,
        c: &mut Context<'_>,
        source: &FsPath,
        destination: &FsPath,
        source_metadata: &std::fs::Metadata,
        destination_metadata: &std::fs::Metadata,
    ) -> Result<(), RootedError> {
        if source_metadata.dev() == destination_metadata.dev()
            && source_metadata.ino() == destination_metadata.ino()
        {
            return Err(self.refuse(c, Refusal::Same, &source.shown, &destination.shown));
        }
        let refusal = match (source_metadata.is_dir(), destination_metadata.is_dir()) {
            (true, false) => Refusal::DirectoryToNonDirectory,
            (false, true) => Refusal::NonDirectoryToDirectory,
            _ => return Ok(()),
        };
        Err(self.refuse(c, refusal, &source.shown, &destination.shown))
    }

    /// `getStats`: dispatch on the source's type.
    fn copy(
        &self,
        c: &mut Context<'_>,
        source: &FsPath,
        destination: &FsPath,
    ) -> Result<(), RootedError> {
        use std::os::unix::fs::FileTypeExt;
        let syscall = if self.options.dereference {
            "stat"
        } else {
            "lstat"
        };
        let metadata = self.metadata(&source.io);
        let metadata = failure::check(c, metadata, Syscall::at(syscall, &source.shown))?;
        let kind = metadata.file_type();
        if kind.is_dir() {
            ensure(self.options.recursive, || {
                self.refuse(c, Refusal::Directory, &source.shown, &destination.shown)
            })?;
            return self.directory(c, source, destination, &metadata);
        }
        if kind.is_file() || kind.is_char_device() || kind.is_block_device() {
            return self.file(c, source, destination, &metadata);
        }
        if kind.is_symlink() {
            return self.link(c, source, destination);
        }
        let refusal = if kind.is_socket() {
            Refusal::Socket
        } else if kind.is_fifo() {
            Refusal::Fifo
        } else {
            Refusal::Unknown
        };
        Err(self.refuse(c, refusal, &source.shown, &destination.shown))
    }

    fn file(
        &self,
        c: &mut Context<'_>,
        source: &FsPath,
        destination: &FsPath,
        metadata: &std::fs::Metadata,
    ) -> Result<(), RootedError> {
        if !self.clear_destination(c, destination)? {
            return Ok(());
        }
        let copied = super::ops::copy_file_contents(&source.io, &destination.io, self.options.mode);
        failure::check(
            c,
            copied,
            Syscall::between("copyfile", &source.shown, &destination.shown),
        )?;
        if self.options.preserve_timestamps {
            preserve_times(c, destination, metadata)?;
        }
        Ok(())
    }

    /// Removes an existing file at `destination` for `force`; `false` when the existing file
    /// stays and the copy is skipped.
    fn clear_destination(
        &self,
        c: &mut Context<'_>,
        destination: &FsPath,
    ) -> Result<bool, RootedError> {
        if std::fs::symlink_metadata(&destination.io).is_err() {
            return Ok(true);
        }
        if !self.options.force {
            if self.options.error_on_exist {
                let message = format!("{} already exists", destination.shown);
                return Err(failure::coded(
                    c,
                    Coded::CopyExists,
                    &message,
                    "cp",
                    &destination.shown,
                ));
            }
            return Ok(false);
        }
        let removed = std::fs::remove_file(&destination.io);
        failure::check(c, removed, Syscall::at("unlink", &destination.shown))?;
        Ok(true)
    }

    fn directory(
        &self,
        c: &mut Context<'_>,
        source: &FsPath,
        destination: &FsPath,
        metadata: &std::fs::Metadata,
    ) -> Result<(), RootedError> {
        let created = std::fs::symlink_metadata(&destination.io).is_err();
        if created {
            let made = std::fs::create_dir(&destination.io);
            failure::check(c, made, Syscall::at("mkdir", &destination.shown))?;
        }
        self.copy_entries(c, source, destination)?;
        if created {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::set_permissions(
                &destination.io,
                std::fs::Permissions::from_mode(metadata.mode()),
            );
            failure::check(c, mode, Syscall::at("chmod", &destination.shown))?;
        }
        Ok(())
    }

    /// Copies every entry of the source directory into the destination. Only the top-level
    /// source is dereferenced; entries are copied as they are.
    fn copy_entries(
        &self,
        c: &mut Context<'_>,
        source: &FsPath,
        destination: &FsPath,
    ) -> Result<(), RootedError> {
        let nested = Copy {
            options: Options {
                dereference: false,
                ..self.options
            },
        };
        let entries = crate::modules::fs_directory_shared_vm::scan_unsorted(&source.io);
        let entries = failure::check(c, entries, Syscall::bare("opendir"))?;
        for entry in entries {
            let name = entry.name.to_string_lossy();
            let item = |parent: &FsPath| FsPath {
                io: parent.io.join(&entry.name),
                shown: super::ops::join_shown(&parent.shown, &name),
            };
            let (source_item, destination_item) = (item(source), item(destination));
            if !nested.admits(c, &source_item.shown, &destination_item.shown)? {
                continue;
            }
            nested.check(c, &source_item, &destination_item)?;
            nested.copy(c, &source_item, &destination_item)?;
        }
        Ok(())
    }

    fn link(
        &self,
        c: &mut Context<'_>,
        source: &FsPath,
        destination: &FsPath,
    ) -> Result<(), RootedError> {
        let target = std::fs::read_link(&source.io);
        let mut target = failure::check(c, target, Syscall::at("readlink", &source.shown))?;
        let cwd = node_state(c).borrow().cwd.clone();
        let cwd = cwd
            .current_path()
            .map_err(|error| RootedError::host(error.to_string()))?;
        let cwd = cwd.to_string_lossy();
        if !self.options.verbatim_symlinks && target.is_relative() {
            target = resolve(&source.shown, &target, &cwd);
        }
        self.replace_link(c, &target, &cwd, destination)?;
        let linked = std::os::unix::fs::symlink(&target, &destination.io);
        let shown = target.to_string_lossy().into_owned();
        failure::check(
            c,
            linked,
            Syscall::between("symlink", &shown, &destination.shown),
        )
    }

    /// An existing link is replaced; over any other file the link fails as `symlink` fails
    /// there (`readlink` of it reports `EINVAL`).
    fn replace_link(
        &self,
        c: &mut Context<'_>,
        target: &Path,
        cwd: &str,
        destination: &FsPath,
    ) -> Result<(), RootedError> {
        let Ok(existing) = std::fs::read_link(&destination.io) else {
            return Ok(());
        };
        let existing = if existing.is_relative() {
            resolve(&destination.shown, &existing, cwd)
        } else {
            existing
        };
        if is_subdirectory(target, &existing) {
            let (target, existing) = (
                target.to_string_lossy().into_owned(),
                existing.to_string_lossy().into_owned(),
            );
            return Err(self.refuse(c, Refusal::Subdirectory, &target, &existing));
        }
        let removed = std::fs::remove_file(&destination.io);
        failure::check(c, removed, Syscall::at("unlink", &destination.shown))
    }
}

/// `utimensat` on the destination, with the source's access and modification times.
fn preserve_times(
    c: &mut Context<'_>,
    destination: &FsPath,
    metadata: &std::fs::Metadata,
) -> Result<(), RootedError> {
    let times = [
        (metadata.atime(), metadata.atime_nsec()),
        (metadata.mtime(), metadata.mtime_nsec()),
    ]
    .map(|(seconds, nanoseconds)| libc::timespec {
        tv_sec: seconds as libc::time_t,
        tv_nsec: nanoseconds as libc::c_long,
    });
    let set = super::ops::c_path(&destination.io).and_then(|raw| {
        // SAFETY: `raw` is NUL-terminated and `times` holds two timespecs.
        let code = unsafe { libc::utimensat(libc::AT_FDCWD, raw.as_ptr(), times.as_ptr(), 0) };
        if code == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    });
    failure::check(c, set, Syscall::at("utime", &destination.shown))
}

/// `path.resolve(path.dirname(link), target)`: a link's target as an absolute path.
fn resolve(link: &str, target: &Path, cwd: &str) -> PathBuf {
    let directory = crate::modules::path_algorithms::posix::dirname_str(link);
    PathBuf::from(crate::modules::path_algorithms::posix::resolve_strings(
        &[directory, target.to_string_lossy().into_owned()],
        cwd,
    ))
}

/// `isSrcSubdir(src, dest)`: whether `destination` lies inside `source`.
fn is_subdirectory(source: &Path, destination: &Path) -> bool {
    let normalize = |path: &Path| {
        PathBuf::from(crate::modules::path_algorithms::posix::resolve_strings(
            &[path.to_string_lossy().into_owned()],
            "/",
        ))
    };
    let (source, destination) = (normalize(source), normalize(destination));
    destination != source && destination.starts_with(&source)
}
