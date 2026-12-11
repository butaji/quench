//! Reading what a path or descriptor is: `stat`, `lstat`, `fstat`, `statfs` and the metadata they report.

use super::reply::{c_path, nothing, status, with_descriptor};
use super::*;

/// `options.bigint` and `options.throwIfNoEntry` of a stat call.
fn stat_options(c: &mut Context<'_>, options: RootId) -> Result<(bool, bool), RootedError> {
    if is_undefined(c, options) {
        return Ok((false, true));
    }
    let bigint = get(c, options, "bigint")?;
    let bigint = c.truthy_rooted(bigint)?;
    let throw = get(c, options, "throwIfNoEntry")?;
    let throw = !c
        .rooted_value(throw)
        .is_some_and(|value| value.as_bool() == Some(false));
    Ok((bigint, throw))
}

fn stats_reply(
    c: &mut Context<'_>,
    metadata: &std::fs::Metadata,
    bigint: bool,
) -> Result<Reply, RootedError> {
    let record = super::super::stats::StatRecord::of(Some(metadata));
    super::super::stats::stats(c, &record, bigint).map(Reply::Value)
}

pub(crate) fn metadata(path: &Path, follow: bool) -> io::Result<std::fs::Metadata> {
    if follow {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    }
}

fn missing(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR))
}

pub(super) fn stat(c: &mut Context<'_>, args: &[RootId], follow: Follow, flavor: Flavor) -> Call {
    let path = args::path(c, args[0], "path")?;
    let (bigint, throw) = stat_options(c, args[1])?;
    let name = if follow == Follow::Yes {
        "stat"
    } else {
        "lstat"
    };
    Ok(match metadata(&path.io, follow == Follow::Yes) {
        Ok(metadata) => stats_reply(c, &metadata, bigint),
        Err(error) if !throw && flavor == Flavor::Sync && missing(&error) => nothing(c),
        Err(error) => Err(failure::system(c, &error, Syscall::at(name, &path.shown))),
    })
}

pub(super) fn fstat(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let fd = args::fd(c, args[0])?;
    let (bigint, _) = stat_options(c, args[1])?;
    Ok(match with_descriptor(c, fd, |file| file.metadata()) {
        Ok(metadata) => stats_reply(c, &metadata, bigint),
        Err(error) => Err(failure::system(c, &error, Syscall::bare("fstat"))),
    })
}

pub(super) fn statfs(c: &mut Context<'_>, args: &[RootId]) -> Call {
    let path = args::path(c, args[0], "path")?;
    let (bigint, _) = stat_options(c, args[1])?;
    let mut buffer = std::mem::MaybeUninit::<libc::statfs>::uninit();
    let result = c_path(&path.io)
        .and_then(|raw| status(unsafe { libc::statfs(raw.as_ptr(), buffer.as_mut_ptr()) }));
    Ok(match result {
        Ok(()) => {
            // SAFETY: `statfs` succeeded and filled the buffer.
            let fields = unsafe { buffer.assume_init() };
            // libuv uses the block size where statfs has no fragment-size field.
            #[cfg(target_os = "linux")]
            let fragment_size = fields.f_frsize;
            #[cfg(not(target_os = "linux"))]
            let fragment_size = fields.f_bsize;
            let values = [
                fields.f_type as i128,
                fields.f_bsize as i128,
                fragment_size as i128,
                fields.f_blocks as i128,
                fields.f_bfree as i128,
                fields.f_bavail as i128,
                fields.f_files as i128,
                fields.f_ffree as i128,
            ];
            super::super::stats::statfs(c, values, bigint).map(Reply::Value)
        }
        Err(error) => Err(failure::system(
            c,
            &error,
            Syscall::at("statfs", &path.shown),
        )),
    })
}
