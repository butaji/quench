//! Directories: listing, creating, removing and the recursive forms of each.

use super::reply::{completed, nothing, status, value};
use super::*;
use crate::modules::fs_directory_shared_vm::Entry;

/// `path.join(parent, name)` for the paths `Dirent`s and errors show.
pub(crate) fn join_shown(parent: &str, name: &str) -> String {
    crate::modules::path_algorithms::posix::join_strings(&[parent.to_owned(), name.to_owned()])
}

/// One directory a recursive listing visits: where it is, how errors and dirents show it,
/// and its path relative to the root (the prefix of a recursive name).
struct Visit {
    io: PathBuf,
    shown: String,
    relative: PathBuf,
}

/// Options of one listing: a recursive listing visits subdirectories, `withFileTypes`
/// yields `Dirent`s, and names are encoded as `encoding` says.
#[derive(Clone, Copy)]
struct Listing {
    recursive: bool,
    with_types: bool,
    encoding: Encoding,
}

/// `readdir(path, { encoding, withFileTypes, recursive })`: the names (or `Dirent`s) in
/// libuv's sorted order; a recursive listing visits subdirectories breadth first.
pub(crate) fn list_directory(
    c: &mut Context<'_>,
    path: &FsPath,
    recursive: bool,
    with_types: bool,
    encoding: Encoding,
) -> Result<RootId, RootedError> {
    let listing = Listing {
        recursive,
        with_types,
        encoding,
    };
    let mut queue = vec![Visit {
        io: path.io.clone(),
        shown: path.shown.clone(),
        relative: PathBuf::new(),
    }];
    let mut results = Vec::new();
    let mut index = 0;
    while index < queue.len() {
        let entries = crate::modules::fs_directory_shared_vm::scan(&queue[index].io);
        let entries = failure::check(c, entries, Syscall::at("scandir", &queue[index].shown))?;
        for entry in entries {
            let child = list_entry(c, &queue[index], entry, listing, &mut results)?;
            queue.extend(child);
        }
        index += 1;
    }
    c.array_rooted(&results)
}

/// One entry of a listing: its name or `Dirent` joins `results`, and a recursive listing
/// descends into it when it is a directory.
fn list_entry(
    c: &mut Context<'_>,
    parent: &Visit,
    entry: Entry,
    listing: Listing,
    results: &mut Vec<RootId>,
) -> Result<Option<Visit>, RootedError> {
    let child = parent.io.join(&entry.name);
    let kind = super::super::dir::resolve_kind(entry.kind, &child);
    let descend = listing.recursive
        && if listing.with_types {
            kind == super::super::UV_DIRENT_DIR
        } else {
            std::fs::metadata(&child).is_ok_and(|metadata| metadata.is_dir())
        };
    let relative = parent.relative.join(&entry.name);
    if listing.with_types {
        let name = listing
            .encoding
            .project(c, entry.name.as_bytes().to_vec())?;
        results.push(super::super::dir::dirent(c, name, kind, &parent.shown)?);
    } else {
        let name = if listing.recursive {
            relative.as_os_str()
        } else {
            entry.name.as_os_str()
        };
        results.push(listing.encoding.project(c, name.as_bytes().to_vec())?);
    }
    Ok(descend.then(|| Visit {
        io: child,
        shown: join_shown(&parent.shown, &entry.name.to_string_lossy()),
        relative,
    }))
}

pub(super) fn readdir(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let options = args::options(c, args[1])?;
    let path = args::path(c, args[0], "path")?;
    let recursive = get(c, options, "recursive")?;
    let recursive = if is_nullish(c, recursive) {
        false
    } else {
        args::boolean_option(c, options, "recursive", false)?
    };
    let with_types = get(c, options, "withFileTypes")?;
    let with_types = c.truthy_rooted(with_types)?;
    let encoding = args::encoding(c, options, UTF8)?;
    Ok(list_directory(c, &path, recursive, with_types, encoding).map(Reply::Value))
}

/// `mkdir(path, mode)`, subject to the process umask.
fn make_directory(path: &Path, mode: u32) -> io::Result<()> {
    c_path(path).and_then(|raw| status(unsafe { libc::mkdir(raw.as_ptr(), mode as libc::mode_t) }))
}

/// `mkdir -p`: the first directory it created, if any. A missing ancestor is made first; an
/// existing non-directory fails as `mkdir` fails on it.
pub(crate) fn make_directories(path: &Path, mode: u32) -> io::Result<Option<PathBuf>> {
    match make_directory(path, mode) {
        Ok(()) => return Ok(Some(path.to_owned())),
        Err(error) if error.raw_os_error() == Some(libc::EEXIST) => {
            return if std::fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
                Ok(None)
            } else {
                Err(error)
            };
        }
        Err(error) if error.raw_os_error() != Some(libc::ENOENT) => return Err(error),
        Err(_) => {}
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| io::Error::from_raw_os_error(libc::ENOENT))?;
    let first = make_directories(parent, mode)?;
    match make_directory(path, mode) {
        Ok(()) => Ok(first.or_else(|| Some(path.to_owned()))),
        Err(error)
            if error.raw_os_error() == Some(libc::EEXIST)
                && std::fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) =>
        {
            Ok(first)
        }
        Err(error) => Err(error),
    }
}

pub(super) fn mkdir(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let options = args[1];
    let mut mode = DEFAULT_DIRECTORY_MODE;
    let mut recursive = false;
    if c.rooted_value(options)
        .is_some_and(|value| value.as_number().is_some())
        || c.string_text(options)?.is_some()
    {
        mode = args::mode(c, options, "mode", None)?;
    } else if c.truthy_rooted(options)? {
        recursive = args::boolean_option(c, options, "recursive", false)?;
        let value = get(c, options, "mode")?;
        mode = args::mode(c, value, "options.mode", Some(DEFAULT_DIRECTORY_MODE))?;
    }
    let path = args::path(c, args[0], "path")?;
    if !recursive {
        let result = make_directory(&path.io, mode);
        return Ok(completed(c, result, Syscall::at("mkdir", &path.shown)));
    }
    Ok(match make_directories(&path.io, mode) {
        Ok(Some(first)) => {
            // The first directory made, as the path the caller gave names it.
            let below = path.io.components().count() - first.components().count();
            let shown = (0..below).fold(path.shown.clone(), |shown, _| {
                crate::modules::path_algorithms::posix::dirname_str(&shown)
            });
            value(c.string_rooted(&shown))
        }
        Ok(None) => nothing(c),
        Err(error) => Err(failure::system(
            c,
            &error,
            Syscall::at("mkdir", &path.shown),
        )),
    })
}

pub(super) fn rmdir(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let path = args::path(c, args[0], "path")?;
    let recursive = if c.is_object_rooted(args[1])? {
        get(c, args[1], "recursive")?
    } else {
        c.undefined()
    };
    let result = if c.truthy_rooted(recursive)? {
        let undefined = c.undefined();
        super::super::emit_deprecation(
            c,
            "In future versions of Node.js, fs.rmdir(path, { recursive: true }) will be removed. Use fs.rm(path, { recursive: true }) instead",
            "DEP0147",
            undefined,
        )?;
        remove_tree(&path.io)
    } else {
        std::fs::remove_dir(&path.io)
    };
    Ok(completed(c, result, Syscall::at("rmdir", &path.shown)))
}

/// `rm`'s validated options.
struct RmOptions {
    force: bool,
    recursive: bool,
}

fn rm_options(c: &mut Context<'_>, options: RootId) -> Result<RmOptions, RootedError> {
    if is_undefined(c, options) {
        return Ok(RmOptions {
            force: false,
            recursive: false,
        });
    }
    if is_nullish(c, options) || !c.is_object_rooted(options)? || c.is_array_rooted(options)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    let force = args::boolean_option(c, options, "force", false)?;
    let recursive = args::boolean_option(c, options, "recursive", false)?;
    for name in ["maxRetries", "retryDelay"] {
        let value = get(c, options, name)?;
        if !is_undefined(c, value) {
            args::integer(c, value, &format!("options.{name}"), 0.0, args::MAX_UINT32)?;
        }
    }
    Ok(RmOptions { force, recursive })
}

/// Remove `path`, recursing into directories, never following a symbolic link.
pub(crate) fn remove_tree(path: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

pub(super) fn rm(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let path = args::path(c, args[0], "path")?;
    let options = rm_options(c, args[1])?;
    let metadata = match std::fs::symlink_metadata(&path.io) {
        Ok(metadata) => metadata,
        Err(error) if options.force && error.raw_os_error() == Some(libc::ENOENT) => {
            return Ok(nothing(c));
        }
        Err(error) => {
            return Ok(Err(failure::system(
                c,
                &error,
                Syscall::at("lstat", &path.shown),
            )));
        }
    };
    if metadata.is_dir() && !options.recursive {
        return Ok(Err(failure::coded(
            c,
            Coded::IsDirectory,
            "is a directory",
            "rm",
            &path.shown,
        )));
    }
    let result = match remove_tree(&path.io) {
        Err(error) if options.force && error.raw_os_error() == Some(libc::ENOENT) => Ok(()),
        result => result,
    };
    Ok(completed(c, result, Syscall::at("rm", &path.shown)))
}
