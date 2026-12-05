//! Read-only mappings registered for write protection, so that a fault maps only the page it
//! touches (`map_touched_pages_only`).

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::segments::{ReleasedSegment, loaded_segments};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::*;

/// Faults on the read-only file mappings map only the touched page. A read fault on a file
/// mapping otherwise maps its cached neighbours too (fault-around, 64 KB, or whole large
/// folios), so code and constants a run never touches stay resident beside what it does. The
/// kernel skips fault-around in a mapping registered with userfaultfd for write protection;
/// these mappings are never written, and asynchronous write protection
/// (`UFFD_FEATURE_WP_ASYNC`, Linux 6.7) needs no handler, so the registration only changes
/// fault-around. The descriptor stays open for the process's life (closing it unregisters);
/// without the feature the mappings keep fault-around.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn map_touched_pages_only() {
    /// The registration is per process; a second one would only open another descriptor.
    static REGISTERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if REGISTERED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if !open_touched_pages_only() {
        return;
    }
    for (start, end) in loaded_segments(ReleasedSegment::Registered) {
        register_touched_pages_only(start, end - start);
    }
}

/// Opens the userfaultfd descriptor `TOUCHED_PAGES_ONLY` holds, with the asynchronous write
/// protection feature; false when the kernel does not provide it.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn open_touched_pages_only() -> bool {
    const UFFD_API: u64 = 0xaa;
    const UFFD_USER_MODE_ONLY: libc::c_int = 1;
    const UFFD_FEATURE_WP_ASYNC: u64 = 1 << 15;
    /// `_IOWR(UFFDIO, _UFFDIO_API, struct uffdio_api)`.
    const UFFDIO_API: libc::c_ulong = 0xc018_aa3f;
    #[repr(C)]
    struct UffdioApi {
        api: u64,
        features: u64,
        ioctls: u64,
    }
    // SAFETY: the descriptor is fresh; both ioctls read and write only the structs passed.
    unsafe {
        let fd = libc::syscall(
            libc::SYS_userfaultfd,
            libc::O_CLOEXEC | libc::O_NONBLOCK | UFFD_USER_MODE_ONLY,
        ) as libc::c_int;
        if fd < 0 {
            return false;
        }
        let mut api = UffdioApi {
            api: UFFD_API,
            features: UFFD_FEATURE_WP_ASYNC,
            ioctls: 0,
        };
        if libc::ioctl(fd, UFFDIO_API, &mut api) != 0 {
            libc::close(fd);
            return false;
        }
        TOUCHED_PAGES_ONLY.store(fd, std::sync::atomic::Ordering::Relaxed);
    }
    true
}

/// The userfaultfd descriptor `map_touched_pages_only` registers mappings with, or `NO_FD`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static TOUCHED_PAGES_ONLY: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(NO_FD);

/// No userfaultfd descriptor: the kernel lacks it or start-up has not opened it.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const NO_FD: libc::c_int = -1;

/// Registers the mapping at `start` for write protection, which turns off fault-around in it
/// (`map_touched_pages_only`); nothing when no descriptor is open. The kernel registers whole
/// pages only, and a mapping spans its last partial page, so `length` is rounded up to it: a
/// compile-cache entry is mapped at its file's length, and with that length every
/// registration had failed, so reading one record faulted in the whole entry (V8-v7 RegExp's
/// 266 KiB, while its heap was at its peak).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn register_touched_pages_only(start: usize, length: usize) {
    let length = length.next_multiple_of(page_size());
    /// `struct uffdio_register` from `<linux/userfaultfd.h>`.
    #[repr(C)]
    struct UffdioRegister {
        start: u64,
        len: u64,
        mode: u64,
        ioctls: u64,
    }
    const UFFDIO_REGISTER_MODE_WP: u64 = 1 << 1;
    /// `_IOWR(UFFDIO, _UFFDIO_REGISTER, struct uffdio_register)`.
    const UFFDIO_REGISTER: libc::c_ulong = 0xc020_aa00;
    let fd = TOUCHED_PAGES_ONLY.load(std::sync::atomic::Ordering::Relaxed);
    if fd == NO_FD {
        return;
    }
    let mut range = UffdioRegister {
        start: start as u64,
        len: length as u64,
        mode: UFFDIO_REGISTER_MODE_WP,
        ioctls: 0,
    };
    // SAFETY: the ioctl reads and writes only `range`; a failed registration leaves the
    // mapping with fault-around.
    unsafe {
        libc::ioctl(fd, UFFDIO_REGISTER, &mut range);
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn map_touched_pages_only() {}
