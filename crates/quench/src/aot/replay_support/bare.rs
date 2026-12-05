//! The strict image support's system calls made directly, on Linux: the image starts at
//! `_start`, with no loader and no C library.

use core::arch::{asm, naked_asm};

use crate::{MILLISECONDS_PER_SECOND, NANOSECONDS_PER_MILLISECOND, TIMESPEC_WORDS};

/// The kernel's call numbers and the registers it takes them in.
#[cfg(target_arch = "x86_64")]
mod call {
    pub(super) const READ: usize = 0;
    pub(super) const WRITE: usize = 1;
    pub(super) const MMAP: usize = 9;
    pub(super) const READLINKAT: usize = 267;
    pub(super) const BRK: usize = 12;
    pub(super) const IOCTL: usize = 16;
    pub(super) const RT_SIGACTION: usize = 13;
    pub(super) const EXIT_GROUP: usize = 231;
    pub(super) const CLOCK_GETTIME: usize = 228;
}
#[cfg(target_arch = "aarch64")]
mod call {
    pub(super) const READ: usize = 63;
    pub(super) const WRITE: usize = 64;
    pub(super) const MMAP: usize = 222;
    pub(super) const READLINKAT: usize = 78;
    pub(super) const BRK: usize = 214;
    pub(super) const IOCTL: usize = 29;
    pub(super) const RT_SIGACTION: usize = 134;
    pub(super) const EXIT_GROUP: usize = 94;
    pub(super) const CLOCK_GETTIME: usize = 113;
}

/// The kernel's call `number` with three arguments.
///
/// # Safety
/// The arguments must be what the call reads and writes.
#[cfg(target_arch = "x86_64")]
unsafe fn syscall(
    number: usize,
    first: usize,
    second: usize,
    third: usize,
    fourth: usize,
) -> isize {
    let result: isize;
    // SAFETY: the caller's contract; `syscall` clobbers rcx and r11.
    unsafe {
        asm!("syscall", inlateout("rax") number as isize => result, in("rdi") first, in("rsi") second, in("rdx") third,
            in("r10") fourth, lateout("rcx") _, lateout("r11") _, options(nostack));
    }
    result
}
#[cfg(target_arch = "aarch64")]
unsafe fn syscall(
    number: usize,
    first: usize,
    second: usize,
    third: usize,
    fourth: usize,
) -> isize {
    let result: isize;
    // SAFETY: the caller's contract.
    unsafe {
        asm!("svc 0", in("x8") number, inlateout("x0") first as isize => result, in("x1") second, in("x2") third,
            in("x3") fourth, options(nostack));
    }
    result
}

/// The process's environment, as its start's stack held it (`start`).
static mut ENVIRONMENT: *const *const u8 = core::ptr::null();
/// The process's arguments and their count, as its start's stack held them (`start`).
static mut ARGUMENTS: *const *const u8 = core::ptr::null();
static mut ARGUMENT_COUNT: usize = 0;
/// The start stack's words besides the argument pointers: the argument count and the null that
/// ends the argument list.
const START_STACK_ARGUMENT_FRAME_WORDS: usize = 2;

/// The process starts here, its stack holding the argument count, the arguments, a null, the
/// environment and a null; `start` runs the image's entry and exits with its status.
#[cfg(target_arch = "x86_64")]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn _start() -> ! {
    naked_asm!("xor ebp, ebp", "mov rdi, rsp", "and rsp, -16", "call {start}", start = sym start)
}
#[cfg(target_arch = "aarch64")]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn _start() -> ! {
    naked_asm!("mov x29, xzr", "mov x30, xzr", "mov x0, sp", "bl {start}", start = sym start)
}

unsafe extern "C" {
    /// The image's entry, which `aot::replay` emits.
    fn main() -> i32;
}

/// Runs the image's entry on the start's `stack` and exits with its status.
///
/// # Safety
/// `stack` must be the process's start stack.
unsafe extern "C" fn start(stack: *const usize) -> ! {
    // SAFETY: the start stack's layout (`_start`).
    unsafe {
        let arguments = *stack;
        ARGUMENT_COUNT = arguments;
        ARGUMENTS = stack.add(1).cast();
        ENVIRONMENT = stack
            .add(arguments + START_STACK_ARGUMENT_FRAME_WORDS)
            .cast();
        let status = main();
        syscall(call::EXIT_GROUP, status as usize, 0, 0, 0);
    }
    loop {}
}

/// The process's argument count.
pub(super) fn argument_count() -> usize {
    // SAFETY: `start` set it before the entry ran.
    unsafe { ARGUMENT_COUNT }
}

/// The process's argument `index`, below `argument_count`.
pub(super) fn argument(index: usize) -> Option<&'static [u8]> {
    // SAFETY: `start` set the list of `ARGUMENT_COUNT` NUL-terminated arguments.
    (index < argument_count()).then(|| unsafe { super::c_bytes(*ARGUMENTS.add(index)) })
}

/// `AT_FDCWD`, the directory a relative path of `readlinkat` starts from.
const AT_FDCWD: isize = -100;

/// Writes the executable's path into `buffer`: its length, 0 where the kernel names none.
pub(super) fn executable_path(buffer: &mut [u8]) -> usize {
    let link = b"/proc/self/exe\0";
    // SAFETY: the kernel reads the NUL-terminated link and writes at most `buffer.len()` bytes.
    let length = unsafe {
        syscall(
            call::READLINKAT,
            AT_FDCWD as usize,
            link.as_ptr() as usize,
            buffer.as_mut_ptr() as usize,
            buffer.len(),
        )
    };
    usize::try_from(length).unwrap_or(0)
}

/// How `grow` extends memory: the program break moves, so memory past a mark stays next to it
/// and a release may reuse it.
pub(super) const GROWTH: super::arena::Growth = super::arena::Growth::ProgramBreak;

/// Ends the process with `status`.
/// The wall clock (`CLOCK_REALTIME`).
const CLOCK_REALTIME: usize = 0;

/// The time now, in whole milliseconds since the epoch, as `Date.now()` reads it.
pub(super) fn time_value() -> f64 {
    let mut time = [0i64; TIMESPEC_WORDS];
    // SAFETY: the call writes a `timespec` (two words) at `time`.
    unsafe {
        syscall(
            call::CLOCK_GETTIME,
            CLOCK_REALTIME,
            time.as_mut_ptr() as usize,
            0,
            0,
        );
    }
    time[0] as f64 * MILLISECONDS_PER_SECOND + (time[1] / NANOSECONDS_PER_MILLISECOND) as f64
}

pub(super) fn exit(status: i32) -> ! {
    // SAFETY: `exit_group` reads only the status and does not return.
    unsafe { syscall(call::EXIT_GROUP, status as usize, 0, 0, 0) };
    loop {}
}

/// `mmap`'s protection and flags for a private anonymous reservation the kernel backs as it is
/// touched, and the descriptor such a mapping names.
const PROT_READ: usize = 0x1;
const PROT_WRITE: usize = 0x2;
const MAP_PRIVATE: usize = 0x2;
const MAP_ANONYMOUS: usize = 0x20;
const MAP_NORESERVE: usize = 0x4000;
const NO_DESCRIPTOR: isize = -1;
/// The largest address `mmap` answers; above it lie the kernel's error codes.
const LAST_ERROR: usize = 4095;

/// Reserves `bytes` of private memory the kernel backs as it is touched: its address, null where
/// the system refuses.
pub(super) fn reserve(bytes: usize) -> *mut u8 {
    let address: usize;
    // SAFETY: a fresh private anonymous mapping, which nothing else addresses.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        asm!("syscall", inlateout("rax") call::MMAP => address, in("rdi") 0usize, in("rsi") bytes,
            in("rdx") PROT_READ | PROT_WRITE, in("r10") MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, in("r8") NO_DESCRIPTOR,
            in("r9") 0usize, lateout("rcx") _, lateout("r11") _, options(nostack));
    }
    // SAFETY: a fresh private anonymous mapping, which nothing else addresses.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        asm!("svc 0", in("x8") call::MMAP, inlateout("x0") 0usize => address, in("x1") bytes,
            in("x2") PROT_READ | PROT_WRITE, in("x3") MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, in("x4") NO_DESCRIPTOR,
            in("x5") 0usize, options(nostack));
    }
    match address > usize::MAX - LAST_ERROR {
        true => core::ptr::null_mut(),
        false => address as *mut u8,
    }
}

/// Moves the program break to `end`, `0` asking where it is: the break then.
pub(super) fn grow(end: usize) -> usize {
    // SAFETY: `brk` reads only the address, and maps or unmaps only the heap past the program's data.
    unsafe { syscall(call::BRK, end, 0, 0, 0) as usize }
}

/// `SIGPIPE` and the size of the kernel's signal set.
const SIGPIPE: usize = 13;
use super::SIG_IGN;
const SIGNAL_SET_BYTES: usize = 8;

/// The kernel's `struct sigaction`.
#[repr(C)]
struct SignalAction {
    handler: usize,
    flags: usize,
    restorer: usize,
    mask: u64,
}

/// `SIGSEGV`, and the flag that hands a handler the fault's `siginfo_t`.
const SIGSEGV: usize = 11;
const SA_SIGINFO: usize = 4;

/// The flag that names the handler's return path; x86-64 delivers no handler without one.
#[cfg(target_arch = "x86_64")]
const SA_RESTORER: usize = 0x0400_0000;

// The return path of a handler: `rt_sigreturn` (15), which restores the interrupted context.
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".globl quench_signal_return",
    "quench_signal_return:",
    "mov eax, 15",
    "syscall"
);
#[cfg(target_arch = "x86_64")]
unsafe extern "C" {
    fn quench_signal_return();
}

/// The flags and return path a handler given its `siginfo_t` is installed with.
#[cfg(target_arch = "x86_64")]
fn info_handler() -> (usize, usize) {
    (
        SA_SIGINFO | SA_RESTORER,
        quench_signal_return as *const () as usize,
    )
}
#[cfg(target_arch = "aarch64")]
fn info_handler() -> (usize, usize) {
    (SA_SIGINFO, 0)
}

/// Runs `handler` on a fault (`SIG_DFL` for the default), given the fault's `siginfo_t`.
pub(super) fn on_fault(handler: usize) {
    let (flags, restorer) = info_handler();
    let action = SignalAction {
        handler,
        flags,
        restorer,
        mask: 0,
    };
    // SAFETY: the kernel reads `action` and writes no old action.
    unsafe {
        syscall(
            call::RT_SIGACTION,
            SIGSEGV,
            (&raw const action) as usize,
            0,
            SIGNAL_SET_BYTES,
        )
    };
}

pub(super) fn ignore_sigpipe() {
    let action = SignalAction {
        handler: SIG_IGN,
        flags: 0,
        restorer: 0,
        mask: 0,
    };
    // SAFETY: the kernel reads `action` and writes no old action.
    unsafe {
        syscall(
            call::RT_SIGACTION,
            SIGPIPE,
            (&raw const action) as usize,
            0,
            SIGNAL_SET_BYTES,
        )
    };
}

/// # Safety
/// `bytes` must address `length` writable bytes.
pub(super) unsafe fn read(fd: i32, bytes: *mut u8, length: usize) -> isize {
    // SAFETY: the caller's contract.
    unsafe { syscall(call::READ, fd as usize, bytes as usize, length, 0) }
}

/// # Safety
/// `bytes` must address `length` readable bytes.
pub(super) unsafe fn write(fd: i32, bytes: *const u8, length: usize) -> isize {
    // SAFETY: the caller's contract.
    unsafe { syscall(call::WRITE, fd as usize, bytes as usize, length, 0) }
}

/// `TCGETS`, which a terminal answers with its settings, and the size of those settings.
const TCGETS: usize = 0x5401;
const TERMIOS_BYTES: usize = 60;

/// Whether `fd` is a terminal, as `isatty` asks it.
pub(super) fn is_terminal(fd: i32) -> bool {
    let mut settings = [0u8; TERMIOS_BYTES];
    // SAFETY: the kernel writes at most the settings' bytes.
    unsafe {
        syscall(
            call::IOCTL,
            fd as usize,
            TCGETS,
            settings.as_mut_ptr() as usize,
            0,
        ) == 0
    }
}

/// The bytes of the variable `name`: the first `name=value` entry of the environment.
pub(super) fn variable(name: &[u8]) -> Option<&'static [u8]> {
    // SAFETY: `start` set the environment, a null-terminated list of NUL-terminated entries.
    let mut entry = unsafe { ENVIRONMENT };
    loop {
        // SAFETY: as above.
        let text = unsafe { *entry };
        if text.is_null() {
            return None;
        }
        // SAFETY: as above.
        if let Some(value) = unsafe { value_of(text, name) } {
            return Some(value);
        }
        // SAFETY: the list ends with its null, which ends the loop first.
        entry = unsafe { entry.add(1) };
    }
}

/// The value of the environment entry `text` when it is `name=value`. An entry that names
/// another variable is read only up to its first difference from `name`, so a lookup costs
/// the entries it passes, not their bytes.
///
/// # Safety
/// `text` must end with a NUL and outlive the image's run.
unsafe fn value_of(text: *const u8, name: &[u8]) -> Option<&'static [u8]> {
    for (at, &expected) in name.iter().enumerate() {
        // SAFETY: a mismatch, the NUL included, returns before the read passes the NUL.
        if unsafe { *text.add(at) } != expected {
            return None;
        }
    }
    // SAFETY: the bytes up to here matched `name`, none of them the NUL.
    let rest = unsafe { text.add(name.len()) };
    // SAFETY: as above; the value runs to the entry's NUL.
    (unsafe { *rest } == b'=').then(|| unsafe { super::c_bytes(rest.add(1)) })
}

/// The memory routines the compiler may call, which the C library provides elsewhere; the
/// crate builds without builtins, so these loops stay loops. A copy moves a word a step, then
/// the bytes past the last whole word: a byte a step cost a string's copy five instructions a byte.
/// Front to back, each word read before its write, so a copy to a lower address may overlap.
#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(to: *mut u8, from: *const u8, length: usize) -> *mut u8 {
    const WORD: usize = core::mem::size_of::<usize>();
    let words = length / WORD * WORD;
    let mut at = 0;
    while at < words {
        // SAFETY: the caller's contract; a word's bytes lie below `length`.
        unsafe { to.add(at).cast::<usize>().write_unaligned(from.add(at).cast::<usize>().read_unaligned()) };
        at += WORD;
    }
    while at < length {
        // SAFETY: the caller's contract.
        unsafe { *to.add(at) = *from.add(at) };
        at += 1;
    }
    to
}

/// A copy whose ranges may overlap: back to front where the target lies past the source.
#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(to: *mut u8, from: *const u8, length: usize) -> *mut u8 {
    if to.cast_const() <= from {
        // SAFETY: the caller's contract; front to back reads each byte before it is written.
        return unsafe { memcpy(to, from, length) };
    }
    for at in (0..length).rev() {
        // SAFETY: the caller's contract.
        unsafe { *to.add(at) = *from.add(at) };
    }
    to
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memset(to: *mut u8, byte: i32, length: usize) -> *mut u8 {
    for at in 0..length {
        // SAFETY: the caller's contract.
        unsafe { *to.add(at) = byte as u8 };
    }
    to
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(left: *const u8, right: *const u8, length: usize) -> i32 {
    for at in 0..length {
        // SAFETY: the caller's contract.
        let (a, b) = unsafe { (*left.add(at), *right.add(at)) };
        if a != b {
            return i32::from(a) - i32::from(b);
        }
    }
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn bcmp(left: *const u8, right: *const u8, length: usize) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { memcmp(left, right, length) }
}
