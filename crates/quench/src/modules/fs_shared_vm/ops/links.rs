//! Paths that name other paths: copies, links, renames, removals of links, and `realpath`.

use super::reply::{completed, valid_mode};
use super::*;

/// `uv_fs_copyfile`: the source's bytes and mode in a new or truncated destination.
pub(crate) fn copy_file_contents(source: &Path, destination: &Path, mode: i32) -> io::Result<()> {
    let mut input = std::fs::File::open(source)?;
    let metadata = input.metadata()?;
    if metadata.is_dir() {
        return Err(io::Error::from_raw_os_error(libc::EISDIR));
    }
    let mut options = std::fs::OpenOptions::new();
    options
        .write(true)
        .create(true)
        .truncate(true)
        .mode(metadata.permissions().mode());
    if mode & super::super::UV_FS_COPYFILE_EXCL != 0 {
        options.create_new(true);
    }
    let mut output = options.open(destination)?;
    if mode & super::super::UV_FS_COPYFILE_FICLONE_FORCE != 0 {
        return Err(io::Error::from_raw_os_error(libc::ENOTSUP));
    }
    io::copy(&mut input, &mut output)?;
    output.set_permissions(metadata.permissions())
}

pub(super) fn copy_file(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let source = args::path(c, args[0], "src")?;
    let destination = args::path(c, args[1], "dest")?;
    let mode = valid_mode(c, args[THIRD], MAX_COPY_MODE, 0)?;
    let result = copy_file_contents(&source.io, &destination.io, mode);
    Ok(completed(
        c,
        result,
        Syscall::between("copyfile", &source.shown, &destination.shown),
    ))
}

pub(super) fn symlink(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let target = args::path_as_given(c, args[0], "target")?;
    let path = args::path(c, args[1], "path")?;
    let link_type = args[THIRD];
    if !is_nullish(c, link_type)
        && !matches!(
            c.string_text(link_type)?.as_deref(),
            Some("dir" | "file" | "junction")
        )
    {
        let received = c.to_string(link_type)?;
        let message = format!(
            "Symlink type must be one of \"dir\", \"file\", or \"junction\". Received \"{received}\""
        );
        return Err(failure::plain(
            c,
            crate::modules::codes::FS_INVALID_SYMLINK_TYPE,
            &message,
            false,
        ));
    }
    let result = std::os::unix::fs::symlink(&target.io, &path.io);
    Ok(completed(
        c,
        result,
        Syscall::between("symlink", &target.shown, &path.shown),
    ))
}

/// Two paths, named `from` and `to` in the arguments and `name` in the syscall, with `operate`
/// doing the work.
fn between(
    c: &mut Context<'_>,
    args: &[RootId],
    (from, to, name): (&str, &str, &'static str),
    operate: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Call {
    let source = args::path(c, args[0], from)?;
    let destination = args::path(c, args[1], to)?;
    let result = operate(&source.io, &destination.io);
    Ok(completed(
        c,
        result,
        Syscall::between(name, &source.shown, &destination.shown),
    ))
}

pub(super) fn link(c: &mut Context<'_>, args: &[RootId]) -> Call {
    between(
        c,
        args,
        ("existingPath", "newPath", "link"),
        |from, to| std::fs::hard_link(from, to),
    )
}

pub(super) fn rename(c: &mut Context<'_>, args: &[RootId]) -> Call {
    between(c, args, ("oldPath", "newPath", "rename"), |from, to| std::fs::rename(from, to))
}

pub(super) fn unlink(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let path = args::path(c, args[0], "path")?;
    let result = std::fs::remove_file(&path.io);
    Ok(completed(c, result, Syscall::at("unlink", &path.shown)))
}

pub(super) fn readlink(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let options = args::options(c, args[1])?;
    let path = args::path(c, args[0], "oldPath")?;
    let encoding = args::encoding(c, options, UTF8)?;
    Ok(match std::fs::read_link(&path.io) {
        Ok(target) => encoding
            .project(c, target.as_os_str().as_bytes().to_vec())
            .map(Reply::Value),
        Err(error) => Err(failure::system(
            c,
            &error,
            Syscall::at("readlink", &path.shown),
        )),
    })
}

/// Where `realpathSync`'s walk of the absolute `path` fails: the first prefix whose `lstat`
/// fails, or whose link `stat` cannot follow.
fn failing_prefix(path: &Path) -> Option<(&'static str, PathBuf, io::Error)> {
    let mut prefix = PathBuf::new();
    for component in path.components() {
        prefix.push(component);
        match std::fs::symlink_metadata(&prefix) {
            Err(error) => return Some(("lstat", prefix, error)),
            Ok(metadata) if metadata.file_type().is_symlink() => {
                if let Err(error) = std::fs::metadata(&prefix) {
                    return Some(("stat", prefix, error));
                }
            }
            Ok(_) => {}
        }
    }
    None
}

pub(super) fn realpath(c: &mut Context<'_>, args: &[RootId], native: bool) -> Call {
    let path = args::path(c, args[0], "path")?;
    let options = args::options(c, args[1])?;
    let encoding = args::encoding(c, options, UTF8)?;
    Ok(match std::fs::canonicalize(&path.io) {
        Ok(resolved) => encoding
            .project(c, resolved.as_os_str().as_bytes().to_vec())
            .map(Reply::Value),
        Err(error) if !native => {
            let cwd = crate::modules::js::node_state(c).borrow().cwd.clone();
            let cwd = cwd
                .current_path()
                .map_err(|error| RootedError::host(error.to_string()))?;
            let absolute = crate::modules::path_algorithms::posix::resolve_strings(
                std::slice::from_ref(&path.shown),
                &cwd.to_string_lossy(),
            );
            match failing_prefix(Path::new(&absolute)) {
                Some((syscall, prefix, error)) => Err(failure::system(
                    c,
                    &error,
                    Syscall::at(syscall, &prefix.to_string_lossy()),
                )),
                None => Err(failure::system(c, &error, Syscall::at("lstat", &absolute))),
            }
        }
        Err(error) => Err(failure::system(
            c,
            &error,
            Syscall::at("realpath", &path.shown),
        )),
    })
}
