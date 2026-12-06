//! Permissions, ownership and timestamps: the attribute changes of a path or a descriptor.

use super::reply::{c_path, completed, raw_descriptor, status, valid_mode};
use super::*;

pub(super) fn access(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let path = args::path(c, args[0], "path")?;
    let mode = valid_mode(c, args[1], MAX_ACCESS_MODE, libc::F_OK)?;
    let result =
        c_path(&path.io).and_then(|target| status(unsafe { libc::access(target.as_ptr(), mode) }));
    Ok(completed(c, result, Syscall::at("access", &path.shown)))
}

pub(super) fn chmod(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let path = args::path(c, args[0], "path")?;
    let mode = args::mode(c, args[1], "mode", None)?;
    let result = std::fs::set_permissions(&path.io, std::fs::Permissions::from_mode(mode));
    Ok(completed(c, result, Syscall::at("chmod", &path.shown)))
}

pub(super) fn fchmod(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let fd = args::fd(c, args[0])?;
    let mode = args::mode(c, args[1], "mode", None)?;
    let result = raw_descriptor(c, fd, |raw| unsafe {
        libc::fchmod(raw, mode as libc::mode_t)
    });
    Ok(completed(c, result, Syscall::bare("fchmod")))
}

/// The file an ownership or time change applies to: a path, or a descriptor.
enum Target {
    Path(FsPath, Follow),
    Descriptor(i32),
}

fn target(
    c: &mut Context<'_>,
    value: RootId,
    follow: Option<Follow>,
) -> Result<Target, RootedError> {
    Ok(match follow {
        Some(follow) => Target::Path(args::path(c, value, "path")?, follow),
        None => Target::Descriptor(args::fd(c, value)?),
    })
}

pub(super) fn chown(c: &mut Context<'_>, args: &[RootId], follow: Option<Follow>) -> Call {
    let target = target(c, args[0], follow)?;
    let uid = args::integer(c, args[1], "uid", -1.0, MAX_USER_ID)? as i64 as libc::uid_t;
    let gid = args::integer(c, args[THIRD], "gid", -1.0, MAX_USER_ID)? as i64 as libc::gid_t;
    Ok(match target {
        Target::Path(path, follow) => {
            let result = c_path(&path.io).and_then(|raw| {
                status(match follow {
                    Follow::Yes => unsafe { libc::chown(raw.as_ptr(), uid, gid) },
                    Follow::No => unsafe { libc::lchown(raw.as_ptr(), uid, gid) },
                })
            });
            let name = if follow == Follow::Yes {
                "chown"
            } else {
                "lchown"
            };
            completed(c, result, Syscall::at(name, &path.shown))
        }
        Target::Descriptor(fd) => {
            let result = raw_descriptor(c, fd, |raw| unsafe { libc::fchown(raw, uid, gid) });
            completed(c, result, Syscall::bare("fchown"))
        }
    })
}

/// `ToTimespec(seconds)`: whole seconds and the nanoseconds of the fraction.
fn timespec(seconds: f64) -> libc::timespec {
    const NANOSECONDS_PER_SECOND: f64 = 1e9;
    let whole = seconds.floor();
    libc::timespec {
        tv_sec: whole as libc::time_t,
        tv_nsec: ((seconds - whole) * NANOSECONDS_PER_SECOND) as libc::c_long,
    }
}

pub(super) fn utimes(c: &mut Context<'_>, args: &[RootId], follow: Option<Follow>) -> Call {
    let target = target(c, args[0], follow)?;
    let atime = args::timestamp(c, args[1], "time")?;
    let mtime = args::timestamp(c, args[THIRD], "time")?;
    let times = [timespec(atime), timespec(mtime)];
    Ok(match target {
        Target::Path(path, follow) => {
            let flags = if follow == Follow::Yes {
                0
            } else {
                libc::AT_SYMLINK_NOFOLLOW
            };
            let result = c_path(&path.io).and_then(|raw| {
                status(unsafe {
                    libc::utimensat(libc::AT_FDCWD, raw.as_ptr(), times.as_ptr(), flags)
                })
            });
            let name = if follow == Follow::Yes {
                "utime"
            } else {
                "lutime"
            };
            completed(c, result, Syscall::at(name, &path.shown))
        }
        Target::Descriptor(fd) => {
            let result =
                raw_descriptor(c, fd, |raw| unsafe { libc::futimens(raw, times.as_ptr()) });
            completed(c, result, Syscall::bare("futime"))
        }
    })
}
