use super::*;

/// `wait4` reports the reaped child's resource usage; Linux counts `ru_maxrss` in KiB.
#[cfg(target_os = "linux")]
const MAXRSS_UNIT_BYTES: u64 = 1024;
/// `timeval` counts microseconds.
#[cfg(target_os = "linux")]
const NANOS_PER_MICRO: u32 = 1_000;

/// Reap `child` if it has exited, recording its peak RSS.
#[cfg(target_os = "linux")]
pub(super) fn try_wait(
    child: &mut std::process::Child,
    usage: &mut Option<ResourceUsage>,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    reap(child, libc::WNOHANG, usage)
}

/// Reap `child`, blocking until it exits, recording its peak RSS.
#[cfg(target_os = "linux")]
pub(super) fn wait(
    child: &mut std::process::Child,
    usage: &mut Option<ResourceUsage>,
) -> std::io::Result<std::process::ExitStatus> {
    loop {
        if let Some(status) = reap(child, 0, usage)? {
            return Ok(status);
        }
    }
}

#[cfg(target_os = "linux")]
fn reap(
    child: &mut std::process::Child,
    options: libc::c_int,
    observed: &mut Option<ResourceUsage>,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    use std::os::unix::process::ExitStatusExt;
    let mut status = 0;
    // SAFETY: zeroed rusage is a valid output buffer for wait4.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `child` is this process's unreaped child.
    let pid = unsafe { libc::wait4(child.id() as libc::pid_t, &mut status, options, &mut usage) };
    match pid {
        0 => Ok(None),
        pid if pid < 0 => Err(std::io::Error::last_os_error()),
        _ => {
            let time = |time: libc::timeval| {
                Duration::new(time.tv_sec as u64, (time.tv_usec as u32) * NANOS_PER_MICRO)
            };
            *observed = u64::try_from(usage.ru_maxrss)
                .ok()
                .map(|kib| ResourceUsage {
                    peak_rss_bytes: kib * MAXRSS_UNIT_BYTES,
                    cpu: time(usage.ru_utime) + time(usage.ru_stime),
                });
            Ok(Some(std::process::ExitStatus::from_raw(status)))
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn try_wait(
    child: &mut std::process::Child,
    _: &mut Option<ResourceUsage>,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    child.try_wait()
}

#[cfg(not(target_os = "linux"))]
pub(super) fn wait(
    child: &mut std::process::Child,
    _: &mut Option<ResourceUsage>,
) -> std::io::Result<std::process::ExitStatus> {
    child.wait()
}
