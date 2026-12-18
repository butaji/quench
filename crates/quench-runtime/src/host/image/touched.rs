//! Read-only mappings registered for write protection, so that a fault maps only the page it
//! touches (`map_touched_pages_only`).

use super::{Action, walk};
use quench_stack::lazy::{Compute, SharedLazy};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// One registration per process. Keeping the descriptor alive preserves the
/// kernel's registrations. A failed probe is cached too.
static REGISTRATION: SharedLazy<Compute<Option<OwnedFd>>> = SharedLazy::computed(|| {
    if let Some(fd) = open_touched_pages_only() {
        walk(Register(&fd));
        return Some(fd);
    }
    walk(AdviseRandom);
    None
});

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
/// without the feature, `MADV_RANDOM` suppresses kernel read-ahead windows across the mappings.
pub fn map_touched_pages_only() {
    REGISTRATION.prefetch(());
}

/// Opens a descriptor only if the kernel supports asynchronous write protection.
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
        let mut api = UffdioApi { api: UFFD_API, features: UFFD_FEATURE_WP_ASYNC, ioctls: 0 };
        (libc::ioctl(fd.as_raw_fd(), UFFDIO_API, &mut api) == 0).then_some(fd)
    }
}

struct AdviseRandom;

impl Action for AdviseRandom {
    type Scope = super::AllImages;
    const REGISTER: bool = true;

    fn apply(&self, start: usize, end: usize, _page: usize) {
        // SAFETY: read-only image mappings; MADV_RANDOM suppresses sequential readahead windows.
        unsafe {
            libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_RANDOM);
        }
    }
}

struct Register<'a>(&'a OwnedFd);

impl Action for Register<'_> {
    type Scope = super::AllImages;
    const REGISTER: bool = true;

    fn apply(&self, start: usize, end: usize, _page: usize) {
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
            len: (end - start) as u64,
            mode: UFFDIO_REGISTER_MODE_WP,
            ioctls: 0,
        };
        // SAFETY: the ioctl reads and writes only `range`; a failed registration leaves the
        // mapping with fault-around.
        unsafe {
            libc::ioctl(self.0.as_raw_fd(), UFFDIO_REGISTER, &mut range);
        }
    }
}

#[cfg(test)]
#[test]
fn startup_and_cli_share_one_registration_attempt() {
    map_touched_pages_only();
    let initial = REGISTRATION.peek().expect("startup probed the kernel");
    map_touched_pages_only();
    assert!(std::ptr::eq(initial, REGISTRATION.peek().unwrap()));
    assert_eq!(registration().is_some(), initial.is_some());
}
