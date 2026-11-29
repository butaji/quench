//! The strict image support's system calls through the C library, which the image links and
//! which starts the process.

unsafe extern "C" {
    #[link_name = "write"]
    fn c_write(fd: i32, buf: *const u8, n: usize) -> isize;
    fn isatty(fd: i32) -> i32;
    fn getenv(name: *const u8) -> *const u8;
    fn signal(signal: i32, handler: usize) -> usize;
    fn sbrk(increment: isize) -> usize;
    fn _exit(status: i32) -> !;
}

/// Ends the process with `status`.
pub(super) fn exit(status: i32) -> ! {
    // SAFETY: `_exit` reads only the status.
    unsafe { _exit(status) }
}

/// Whether `grow` extends one region: `sbrk` may hand out memory past another allocator's.
pub(super) const CONTIGUOUS: bool = false;

/// Moves the program break to `end`, `0` asking where it is: the break then.
pub(super) fn grow(end: usize) -> usize {
    // SAFETY: `sbrk` moves only the break.
    unsafe {
        let now = sbrk(0);
        if end > now { sbrk((end - now) as isize); }
        sbrk(0)
    }
}

/// `SIGPIPE` and `SIG_IGN`.
const SIGPIPE: i32 = 13;
const SIG_IGN: usize = 1;

/// The longest variable name `variable` reads, with its NUL: every name the support reads is shorter.
const LONGEST_NAME: usize = 32;

pub(super) fn ignore_sigpipe() {
    // SAFETY: installs the ignoring disposition, which runs no code.
    unsafe { signal(SIGPIPE, SIG_IGN) };
}

/// # Safety
/// `bytes` must address `length` readable bytes.
pub(super) unsafe fn write(fd: i32, bytes: *const u8, length: usize) -> isize {
    // SAFETY: the caller's contract.
    unsafe { c_write(fd, bytes, length) }
}

pub(super) fn is_terminal(fd: i32) -> bool {
    // SAFETY: `isatty` reads only the descriptor number.
    unsafe { isatty(fd) == 1 }
}

/// The bytes of the variable `name`.
pub(super) fn variable(name: &[u8]) -> Option<&'static [u8]> {
    let mut terminated = [0u8; LONGEST_NAME];
    terminated.get_mut(..name.len()).filter(|_| name.len() < LONGEST_NAME)?.copy_from_slice(name);
    // SAFETY: `terminated` ends with a NUL.
    let value = unsafe { getenv(terminated.as_ptr()) };
    // SAFETY: the environment's values end with their NUL and outlive the run.
    (!value.is_null()).then(|| unsafe { super::c_bytes(value) })
}

/// The process's argument count: the C library's start keeps the arguments, which a strict
/// image that reads them does not link against (`aot::residual`).
pub(super) fn argument_count() -> usize {
    0
}

pub(super) fn argument(_: usize) -> Option<&'static [u8]> {
    None
}

pub(super) fn executable_path(_: &mut [u8]) -> usize {
    0
}
