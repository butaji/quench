//! Linux child working directory: the inherited directory descriptor, then an optional relative hop.
use std::{
    fs::File, io, os::fd::AsRawFd, os::unix::process::CommandExt, process::Command, sync::Arc,
};

pub(super) fn fchdir_pre_exec(
    command: &mut Command,
    directory: Arc<File>,
    requested: Option<&str>,
) -> io::Result<()> {
    let relative = requested
        .map(std::ffi::CString::new)
        .transpose()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "cwd contains a null byte"))?;
    // Only async-signal-safe directory syscalls run between fork and exec.
    // The captured CLOEXEC descriptor stays owned until command completion.
    unsafe {
        command.pre_exec(move || {
            if libc::fchdir(directory.as_raw_fd()) != 0 {
                return Err(io::Error::last_os_error());
            }
            if let Some(relative) = &relative {
                if libc::chdir(relative.as_ptr()) != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    Ok(())
}
