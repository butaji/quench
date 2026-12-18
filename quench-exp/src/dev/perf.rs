//! User instructions retired by a child process, from `perf_event_open`: a counter on this
//! process that its children inherit, enabled around one run. Where the host has no PMU (a
//! container or VM: ENOENT, EACCES) the call fails and callers fall back to callgrind.

use std::io::Read;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::path::Path;
use std::process::{Command, Stdio};

unsafe extern "C" {
    fn syscall(number: i64, ...) -> i64;
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

/// `SYS_perf_event_open` on x86-64 Linux.
const SYS_PERF_EVENT_OPEN: i64 = 298;
const PERF_TYPE_HARDWARE: u32 = 0;
const PERF_COUNT_HW_INSTRUCTIONS: u64 = 1;
/// `perf_event_attr` through `sample_type`'s successors, zeroed but for what is set (VER7's size).
const ATTR_SIZE: usize = 128;
const DISABLED: u64 = 1 << 0;
const INHERIT: u64 = 1 << 1;
const EXCLUDE_KERNEL: u64 = 1 << 5;
const EXCLUDE_HV: u64 = 1 << 6;
/// `PERF_EVENT_IOC_ENABLE`, `_DISABLE` and `_RESET`.
const IOC_ENABLE: u64 = 0x2400;
const IOC_DISABLE: u64 = 0x2401;
const IOC_RESET: u64 = 0x2403;

/// The `perf_event_attr` for user instructions: bytes `type`, `size`, `config`, then `flags` at 40.
fn attr() -> [u8; ATTR_SIZE] {
    const FLAGS_AT: usize = 40;
    let mut a = [0u8; ATTR_SIZE];
    a[0..4].copy_from_slice(&PERF_TYPE_HARDWARE.to_ne_bytes());
    a[4..8].copy_from_slice(&(ATTR_SIZE as u32).to_ne_bytes());
    a[8..16].copy_from_slice(&PERF_COUNT_HW_INSTRUCTIONS.to_ne_bytes());
    a[FLAGS_AT..FLAGS_AT + 8].copy_from_slice(&(DISABLED | INHERIT | EXCLUDE_KERNEL | EXCLUDE_HV).to_ne_bytes());
    a
}

fn open() -> Result<OwnedFd, String> {
    let a = attr();
    // SAFETY: `a` is a valid attribute block of its stated size; pid 0 is this process, any cpu.
    let fd = unsafe { syscall(SYS_PERF_EVENT_OPEN, a.as_ptr(), 0i32, -1i32, -1i32, 0u64) };
    if fd < 0 {
        return Err(format!("perf_event_open: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: the kernel returned a new descriptor that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as RawFd) })
}

fn control(fd: &OwnedFd, request: u64) {
    use std::os::fd::AsRawFd;
    // SAFETY: `fd` is a perf event descriptor; these requests take no argument.
    unsafe { ioctl(fd.as_raw_fd(), request, 0) };
}

/// The user instructions `program args` retires.
pub fn instructions(program: &Path, args: &[String]) -> Result<u64, String> {
    let fd = open()?;
    control(&fd, IOC_RESET);
    // Enabled before the spawn so the child is counted from its first instruction; the parent's
    // own spawn work is a constant that a difference of two runs cancels.
    control(&fd, IOC_ENABLE);
    let mut child = Command::new(program).args(args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    control(&fd, IOC_DISABLE);
    let mut count = [0u8; 8];
    std::fs::File::from(fd).read_exact(&mut count).map_err(|e| e.to_string())?;
    Ok(u64::from_ne_bytes(count))
}
