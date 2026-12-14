//! The strict image support's system calls through the C library, which the image links and
//! which starts the process.

use crate::{MILLISECONDS_PER_SECOND, NANOSECONDS_PER_MILLISECOND, TIMESPEC_WORDS};

unsafe extern "C" {
    #[link_name = "read"]
    fn c_read(fd: i32, buf: *mut core::ffi::c_void, n: usize) -> isize;
    #[link_name = "write"]
    fn c_write(fd: i32, buf: *const core::ffi::c_void, n: usize) -> isize;
    fn signal(signal: i32, handler: usize) -> usize;
    fn sigaction(signal: i32, action: *const SignalAction, old: *mut SignalAction) -> i32;
    fn _exit(status: i32) -> !;
    fn clock_gettime(clock: i32, time: *mut i64) -> i32;
    fn mmap(
        address: usize,
        length: usize,
        protection: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> usize;
}

/// The shortest digits of a Number (`number_shortest`): the exact algorithm, which links no crate.
pub(super) use super::number_shortest::shortest as shortest_digits;

/// Ends the process with `status`.
pub(super) fn exit(status: i32) -> ! {
    // SAFETY: `_exit` reads only the status.
    unsafe { _exit(status) }
}

/// `mmap`'s protection and flags for a private anonymous reservation the kernel backs as it is touched.
const PROT_READ_WRITE: i32 = 0x3;
const MAP_PRIVATE: i32 = 0x2;
#[cfg(target_vendor = "apple")]
const MAP_ANONYMOUS: i32 = 0x1000;
#[cfg(not(target_vendor = "apple"))]
const MAP_ANONYMOUS: i32 = 0x20;
/// What `mmap` answers where it refuses.
const MAP_FAILED: usize = usize::MAX;

/// Reserves `bytes` of private memory the kernel backs as it is touched: its address, null where the system refuses.
pub(super) fn reserve(bytes: usize) -> *mut u8 {
    // SAFETY: a fresh private anonymous mapping, which nothing else addresses.
    let address = unsafe {
        mmap(
            0,
            bytes,
            PROT_READ_WRITE,
            MAP_PRIVATE | MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    match address == MAP_FAILED {
        true => core::ptr::null_mut(),
        false => address as *mut u8,
    }
}

/// `SIGPIPE`.
const SIGPIPE: i32 = 13;
use super::SIG_IGN;

/// `SIGSEGV`, the flag that hands a handler the fault's `siginfo_t`, and the C library's
/// `struct sigaction` (a handler, a 1024-bit mask, the flags and a restorer).
const SIGSEGV: i32 = 11;
const SA_SIGINFO: i32 = 4;
const SIGNAL_MASK_WORDS: usize = 16;
#[repr(C)]
struct SignalAction {
    handler: usize,
    mask: [u64; SIGNAL_MASK_WORDS],
    flags: i32,
    restorer: usize,
}

/// Runs `handler` on a fault (`SIG_DFL` for the default), given the fault's `siginfo_t`.
pub(super) fn on_fault(handler: usize) {
    let action = SignalAction {
        handler,
        mask: [0; SIGNAL_MASK_WORDS],
        flags: SA_SIGINFO,
        restorer: 0,
    };
    // SAFETY: the C library reads `action` and writes no old action.
    unsafe { sigaction(SIGSEGV, &raw const action, core::ptr::null_mut()) };
}

pub(super) fn ignore_sigpipe() {
    // SAFETY: installs the ignoring disposition, which runs no code.
    unsafe { signal(SIGPIPE, SIG_IGN) };
}

/// # Safety
/// `bytes` must address `length` writable bytes.
pub(super) unsafe fn read(fd: i32, bytes: *mut u8, length: usize) -> isize {
    // SAFETY: the caller's contract.
    unsafe { c_read(fd, bytes.cast(), length) }
}

/// # Safety
/// `bytes` must address `length` readable bytes.
pub(super) unsafe fn write(fd: i32, bytes: *const u8, length: usize) -> isize {
    // SAFETY: the caller's contract.
    unsafe { c_write(fd, bytes.cast(), length) }
}

/// The process's argument count: the C library's start keeps the arguments, which a strict
/// image that reads them does not link against (`aot::residual`).
pub(super) fn argument_count() -> usize {
    0
}

pub(super) fn argument(_: usize) -> Option<&'static [u8]> {
    None
}

/// The time now, in whole milliseconds since the epoch, as `Date.now()` reads it.
pub(super) fn time_value() -> f64 {
    let time = clock(CLOCK_REALTIME);
    time[0] as f64 * MILLISECONDS_PER_SECOND + (time[1] / NANOSECONDS_PER_MILLISECOND) as f64
}

/// The `timespec` of clock `id`.
fn clock(id: i32) -> [i64; TIMESPEC_WORDS] {
    let mut time = [0i64; TIMESPEC_WORDS];
    // SAFETY: `clock_gettime` writes a `timespec` (two words) at `time`.
    unsafe { clock_gettime(id, time.as_mut_ptr()) };
    time
}

/// The wall clock's id.
const CLOCK_REALTIME: i32 = 0;

pub(super) fn executable_path(_: &mut [u8]) -> usize {
    0
}
