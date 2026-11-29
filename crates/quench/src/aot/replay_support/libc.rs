//! The strict image support's system calls through the C library, which the image links and
//! which starts the process.

unsafe extern "C" {
    #[link_name = "write"]
    fn c_write(fd: i32, buf: *const u8, n: usize) -> isize;
    fn isatty(fd: i32) -> i32;
    fn getenv(name: *const u8) -> *const u8;
    fn signal(signal: i32, handler: usize) -> usize;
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

/// The process's argument count and its arguments, as the C library's start kept them. Darwin
/// hands them to any code in the process (`crt_externs.h`); another C library keeps them to
/// `main`, which an image's entry is, so the support reads none there.
#[cfg(target_os = "macos")]
mod arguments {
    unsafe extern "C" {
        /// The start's argument count.
        fn _NSGetArgc() -> *mut i32;
        /// The start's arguments, `argument_count` NUL-terminated strings.
        fn _NSGetArgv() -> *mut *mut *mut u8;
        /// Writes the executable's path, at most `*size` bytes, and its size in `size`.
        fn _NSGetExecutablePath(buffer: *mut u8, size: *mut u32) -> i32;
    }

    pub(super) fn count() -> usize {
        // SAFETY: the start sets the count before the image's entry runs.
        usize::try_from(unsafe { *_NSGetArgc() }).unwrap_or(0)
    }

    pub(super) fn at(index: usize) -> Option<&'static [u8]> {
        if index == 0 || index >= count() {
            return None;
        }
        // SAFETY: `index` is below the count the start set.
        let argument = unsafe { *(*_NSGetArgv()).add(index) };
        (!argument.is_null()).then(|| unsafe { super::super::c_bytes(argument) })
    }

    pub(super) fn executable_path(buffer: &mut [u8]) -> usize {
        let mut size = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        // SAFETY: the call writes at most `size` bytes at `buffer`.
        let found = unsafe { _NSGetExecutablePath(buffer.as_mut_ptr(), &mut size) } == 0;
        // The call leaves the size it was given on success: the path's end is its NUL.
        if found { buffer.iter().position(|byte| *byte == 0).unwrap_or(buffer.len()) } else { 0 }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn argument_count() -> usize {
    arguments::count()
}

#[cfg(target_os = "macos")]
pub(super) fn argument(index: usize) -> Option<&'static [u8]> {
    arguments::at(index)
}

#[cfg(target_os = "macos")]
pub(super) fn executable_path(buffer: &mut [u8]) -> usize {
    arguments::executable_path(buffer)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn argument_count() -> usize {
    0
}

#[cfg(not(target_os = "macos"))]
pub(super) fn argument(_: usize) -> Option<&'static [u8]> {
    None
}

#[cfg(not(target_os = "macos"))]
pub(super) fn executable_path(_: &mut [u8]) -> usize {
    0
}
