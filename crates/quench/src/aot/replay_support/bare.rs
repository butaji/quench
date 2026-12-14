//! The strict image support's system calls made directly, on Linux: the image starts at
//! `_start`, with no loader and no C library.

use core::arch::{asm, naked_asm};
use core::ffi::c_void;

use crate::{MILLISECONDS_PER_SECOND, NANOSECONDS_PER_MILLISECOND, TIMESPEC_WORDS};

/// The kernel's call numbers and the registers it takes them in.
#[cfg(target_arch = "x86_64")]
mod call {
    pub(super) const READ: usize = 0;
    pub(super) const WRITE: usize = 1;
    pub(super) const MMAP: usize = 9;
    pub(super) const READLINKAT: usize = 267;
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

/// The process's arguments and their count, as its start's stack held them (`start`).
static mut ARGUMENTS: *const *const u8 = core::ptr::null();
static mut ARGUMENT_COUNT: usize = 0;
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
    /// The image's entry, which `aot::residual` emits.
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
        exit(main())
    }
}

/// The process's argument count.
pub(super) fn argument_count() -> usize {
    // SAFETY: `start` set it before the entry ran.
    unsafe { ARGUMENT_COUNT }
}

/// The process's argument `index`, below `argument_count`.
pub(super) fn argument(index: usize) -> Option<&'static [u8]> {
    // SAFETY: `start` set the list of `ARGUMENT_COUNT` NUL-terminated arguments.
    (index < argument_count()).then(|| unsafe { c_bytes(*ARGUMENTS.add(index)) })
}

/// The bytes of a NUL-terminated C string.
///
/// # Safety
/// `text` must end with a NUL and outlive the image's run.
unsafe fn c_bytes(text: *const u8) -> &'static [u8] {
    let mut length = 0;
    // SAFETY: the caller's contract.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: `length` bytes precede the NUL.
    unsafe { core::slice::from_raw_parts(text, length) }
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

/// Ends the process with `status`.
/// The wall clock's id.
const CLOCK_REALTIME: usize = 0;

/// The time now, in whole milliseconds since the epoch, as `Date.now()` reads it.
pub(super) fn time_value() -> f64 {
    let time = clock(CLOCK_REALTIME);
    time[0] as f64 * MILLISECONDS_PER_SECOND + (time[1] / NANOSECONDS_PER_MILLISECOND) as f64
}

/// The `timespec` of clock `id`.
fn clock(id: usize) -> [i64; TIMESPEC_WORDS] {
    let mut time = [0i64; TIMESPEC_WORDS];
    // SAFETY: the call writes a `timespec` (two words) at `time`.
    unsafe { syscall(call::CLOCK_GETTIME, id, time.as_mut_ptr() as usize, 0, 0) };
    time
}

/// The shortest digits of a Number (`number_shortest`): the exact algorithm, which links no crate.
pub(super) use super::number_shortest::shortest as shortest_digits;

pub(super) fn exit(status: i32) -> ! {
    // SAFETY: `exit_group` reads only the status and does not return.
    unsafe { syscall(call::EXIT_GROUP, status as usize, 0, 0, 0) };
    loop {
        core::hint::spin_loop();
    }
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

/// The memory routines the compiler may call, which the C library provides elsewhere; the
/// crate builds without builtins, so these loops stay loops. A short copy is two overlapping
/// moves of the widest unit that fits twice, a long one a word a step then its last 16 bytes:
/// every read of a source byte comes before any write that could reach it, so a copy to a lower
/// address may overlap (`memmove`).
#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(to: *mut c_void, from: *const c_void, length: usize) -> *mut c_void {
    let (to, from) = (to.cast::<u8>(), from.cast::<u8>());
    use core::mem::size_of;
    const HALF: usize = size_of::<u16>();
    const SINGLE: usize = size_of::<u32>();
    const DOUBLE: usize = size_of::<u64>();
    const WIDE: usize = size_of::<u128>();
    // SAFETY: the caller's contract; each arm moves bytes below `length` only.
    unsafe {
        match length {
            0 => {}
            1 => *to = *from,
            HALF..SINGLE => copy_ends::<u16>(to, from, length),
            SINGLE..DOUBLE => copy_ends::<u32>(to, from, length),
            DOUBLE..WIDE => copy_ends::<u64>(to, from, length),
            _ => copy_long(to, from, length),
        }
    }
    to.cast()
}

/// Copies `length` bytes, at least one `T` and at most two, as the `T` that starts them and the `T` that ends them,
/// both read before either is written.
///
/// # Safety
/// `memcpy`'s contract, with `length` within `size_of::<T>()..=2 * size_of::<T>()`.
unsafe fn copy_ends<T: Copy>(to: *mut u8, from: *const u8, length: usize) {
    let end = length - core::mem::size_of::<T>();
    // SAFETY: the caller's contract.
    unsafe {
        let (head, tail) = (
            from.cast::<T>().read_unaligned(),
            from.add(end).cast::<T>().read_unaligned(),
        );
        to.cast::<T>().write_unaligned(head);
        to.add(end).cast::<T>().write_unaligned(tail);
    }
}

/// Copies `length` bytes, at least 16: a word a step up to the last 16 bytes, which are read first and written last.
///
/// # Safety
/// `memcpy`'s contract, with `length` at least `size_of::<u128>()`.
unsafe fn copy_long(to: *mut u8, from: *const u8, length: usize) {
    const WORD: usize = core::mem::size_of::<u64>();
    let end = length - core::mem::size_of::<u128>();
    // SAFETY: the caller's contract; a word read below `end` lies below `length`.
    unsafe {
        let tail = from.add(end).cast::<u128>().read_unaligned();
        let mut at = 0;
        while at < end {
            to.add(at)
                .cast::<u64>()
                .write_unaligned(from.add(at).cast::<u64>().read_unaligned());
            at += WORD;
        }
        to.add(end).cast::<u128>().write_unaligned(tail);
    }
}

/// A copy whose ranges may overlap: back to front where the target lies past the source.
#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(to: *mut c_void, from: *const c_void, length: usize) -> *mut c_void {
    if to.cast_const() <= from {
        // SAFETY: the caller's contract; front to back reads each byte before it is written.
        return unsafe { memcpy(to, from, length) };
    }
    for at in (0..length).rev() {
        // SAFETY: the caller's contract.
        unsafe { *to.cast::<u8>().add(at) = *from.cast::<u8>().add(at) };
    }
    to
}

/// Fills `length` bytes with `byte`: a word a step, the last word written over the step's end; byte by byte below a word.
#[unsafe(no_mangle)]
unsafe extern "C" fn memset(to: *mut c_void, byte: i32, length: usize) -> *mut c_void {
    const WORD: usize = core::mem::size_of::<u64>();
    let bytes = to.cast::<u8>();
    let fill = u64::from_ne_bytes([byte as u8; WORD]);
    let Some(end) = length.checked_sub(WORD) else {
        for at in 0..length {
            // SAFETY: the caller's contract.
            unsafe { *bytes.add(at) = byte as u8 };
        }
        return to;
    };
    // SAFETY: the caller's contract; a word written below `end` lies below `length`.
    unsafe {
        let mut at = 0;
        while at < end {
            bytes.add(at).cast::<u64>().write_unaligned(fill);
            at += WORD;
        }
        bytes.add(end).cast::<u64>().write_unaligned(fill);
    }
    to
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(left: *const c_void, right: *const c_void, length: usize) -> i32 {
    let (left, right) = (left.cast::<u8>(), right.cast::<u8>());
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
unsafe extern "C" fn bcmp(left: *const c_void, right: *const c_void, length: usize) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { memcmp(left, right, length) }
}
