//! Read-only mappings registered for write protection, so that a fault maps only the page it
//! touches (`map_touched_pages_only`).

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::segments::{loaded_segments, ReleasedSegment};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::*;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use quench_stack::lazy::{Block, SharedLazy};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use std::convert::Infallible;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// One registration per process. Keeping the descriptor alive preserves the
/// kernel's registrations. A failed probe is cached too.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
struct Registration;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl Block for Registration {
    type Source = ();
    type Ready = Option<OwnedFd>;
    type Ctx<'c> = ();
    type Error = Infallible;

    fn materialize((): &(), (): ()) -> Result<Option<OwnedFd>, Infallible> {
        let Some(fd) = open_touched_pages_only() else {
            return Ok(None);
        };
        for (start, end) in loaded_segments(ReleasedSegment::Registered) {
            register(&fd, start, end - start);
        }
        Ok(Some(fd))
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static REGISTRATION: SharedLazy<Registration> = SharedLazy::new(());

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn registration() -> Option<&'static OwnedFd> {
    REGISTRATION.peek()?.as_ref()
}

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
    REGISTRATION.prefetch(());
}

/// Opens a descriptor only if the kernel supports asynchronous write protection.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn open_touched_pages_only() -> Option<OwnedFd> {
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
            return None;
        }
        let fd = OwnedFd::from_raw_fd(fd);
        let mut api = UffdioApi {
            api: UFFD_API,
            features: UFFD_FEATURE_WP_ASYNC,
            ioctls: 0,
        };
        (libc::ioctl(fd.as_raw_fd(), UFFDIO_API, &mut api) == 0).then_some(fd)
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn register(fd: &OwnedFd, start: usize, length: usize) {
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
    let mut range = UffdioRegister {
        start: start as u64,
        len: length as u64,
        mode: UFFDIO_REGISTER_MODE_WP,
        ioctls: 0,
    };
    // SAFETY: the ioctl reads and writes only `range`; a failed registration leaves the
    // mapping with fault-around.
    unsafe {
        libc::ioctl(fd.as_raw_fd(), UFFDIO_REGISTER, &mut range);
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn map_touched_pages_only() {}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[test]
fn startup_and_cli_share_one_registration_attempt() {
    map_touched_pages_only();
    let initial = REGISTRATION.get().expect("startup probed the kernel");
    map_touched_pages_only();
    assert!(std::ptr::eq(initial, REGISTRATION.get().unwrap()));
    assert_eq!(registration().is_some(), initial.is_some());
}
