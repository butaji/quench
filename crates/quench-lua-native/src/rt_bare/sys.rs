//! Raw Linux x86-64 syscalls, buffered I/O, and compiler memory intrinsics.

use core::arch::asm;

const SYS_WRITE: usize = 1;
const SYS_MMAP: usize = 9;
const SYS_MUNMAP: usize = 11;
const SYS_MADVISE: usize = 28;
const SYS_EXIT_GROUP: usize = 231;

const STDOUT_FD: usize = 1;
const STDERR_FD: usize = 2;
const PROT_READ_WRITE: usize = 3;
const MAP_PRIVATE_ANON: usize = 0x22;
const MAP_NORESERVE: usize = 0x4000;
const MADV_DONTNEED: usize = 4;
const ERR_MMAP_THRESHOLD: isize = -4095;

const STDOUT_BUF_CAP: usize = 4096;
static mut STDOUT_BUF: [u8; STDOUT_BUF_CAP] = [0; STDOUT_BUF_CAP];
static mut STDOUT_POS: usize = 0;

#[inline]
unsafe fn syscall3(nr: usize, a1: usize, a2: usize, a3: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "syscall",
            in("rax") nr,
            in("rdi") a1,
            in("rsi") a2,
            in("rdx") a3,
            lateout("rax") ret,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

#[inline]
unsafe fn syscall6(
    nr: usize,
    a1: usize,
    a2: usize,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "syscall",
            in("rax") nr,
            in("rdi") a1,
            in("rsi") a2,
            in("rdx") a3,
            in("r10") a4,
            in("r8") a5,
            in("r9") a6,
            lateout("rax") ret,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

pub unsafe fn exit_group(code: i32) -> ! {
    unsafe {
        flush_stdout();
        asm!(
            "syscall",
            in("rax") SYS_EXIT_GROUP,
            in("rdi") code as usize,
            options(noreturn, nostack),
        );
    }
}

unsafe fn mmap_with_flags(bytes: usize, flags: usize) -> *mut u8 {
    let res = unsafe { syscall6(SYS_MMAP, 0, bytes, PROT_READ_WRITE, flags, usize::MAX, 0) };
    if res < 0 && res >= ERR_MMAP_THRESHOLD {
        unsafe { exit_group(1) }
    }
    res as *mut u8
}

pub unsafe fn mmap_anon(bytes: usize) -> *mut u8 {
    unsafe { mmap_with_flags(bytes, MAP_PRIVATE_ANON) }
}

pub unsafe fn mmap_reserve(bytes: usize) -> *mut u8 {
    unsafe { mmap_with_flags(bytes, MAP_PRIVATE_ANON | MAP_NORESERVE) }
}

pub unsafe fn munmap_anon(ptr: *mut u8, bytes: usize) {
    if !ptr.is_null() && bytes > 0 {
        let _ = unsafe { syscall3(SYS_MUNMAP, ptr as usize, bytes, 0) };
    }
}

pub unsafe fn madvise_dontneed(ptr: *mut u8, bytes: usize) {
    if !ptr.is_null() && bytes > 0 {
        let _ = unsafe { syscall3(SYS_MADVISE, ptr as usize, bytes, MADV_DONTNEED) };
    }
}

unsafe fn write_all_fd(fd: usize, mut ptr: *const u8, mut len: usize) {
    while len > 0 {
        let written = unsafe { syscall3(SYS_WRITE, fd, ptr as usize, len) };
        if written <= 0 {
            return;
        }
        let step = written as usize;
        ptr = unsafe { ptr.add(step) };
        len -= step;
    }
}

pub unsafe fn write_stdout(ptr: *const u8, len: usize) {
    unsafe {
        if len >= STDOUT_BUF_CAP {
            flush_stdout();
            write_all_fd(STDOUT_FD, ptr, len);
            return;
        }
        if STDOUT_POS + len > STDOUT_BUF_CAP {
            flush_stdout();
        }
        memcpy((&raw mut STDOUT_BUF).cast::<u8>().add(STDOUT_POS).cast(), ptr.cast(), len);
        STDOUT_POS += len;
    }
}

pub unsafe fn flush_stdout() {
    unsafe {
        if STDOUT_POS > 0 {
            let len = STDOUT_POS;
            STDOUT_POS = 0;
            write_all_fd(STDOUT_FD, (&raw const STDOUT_BUF).cast::<u8>(), len);
        }
    }
}

pub unsafe fn write_stderr(ptr: *const u8, len: usize) {
    unsafe {
        flush_stdout();
        write_all_fd(STDERR_FD, ptr, len);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(
    dst: *mut core::ffi::c_void,
    src: *const core::ffi::c_void,
    n: usize,
) -> *mut core::ffi::c_void {
    if n == 0 {
        return dst;
    }
    let mut d = dst;
    let mut s = src;
    let mut rem = n;
    unsafe {
        asm!(
            "rep movsb",
            inout("rdi") d,
            inout("rsi") s,
            inout("rcx") rem,
            options(nostack),
        );
    }
    let _ = (d, s, rem);
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(
    dst: *mut core::ffi::c_void,
    src: *const core::ffi::c_void,
    n: usize,
) -> *mut core::ffi::c_void {
    if n == 0 || (dst as usize) == (src as usize) {
        return dst;
    }
    if (dst as usize) < (src as usize) || (dst as usize) - (src as usize) >= n {
        return unsafe { memcpy(dst, src, n) };
    }
    let d = dst.cast::<u8>();
    let s = src.cast::<u8>();
    let mut rem = n;
    while rem >= 8 {
        rem -= 8;
        unsafe {
            let v = (s.add(rem) as *const u64).read_unaligned();
            (d.add(rem) as *mut u64).write_unaligned(v);
        }
    }
    while rem > 0 {
        rem -= 1;
        unsafe { *d.add(rem) = *s.add(rem) };
    }
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(
    dst: *mut core::ffi::c_void,
    val: i32,
    n: usize,
) -> *mut core::ffi::c_void {
    if n == 0 {
        return dst;
    }
    let mut d = dst;
    let mut rem = n;
    let byte = val as u8;
    unsafe {
        asm!(
            "rep stosb",
            inout("rdi") d,
            in("al") byte,
            inout("rcx") rem,
            options(nostack),
        );
    }
    let _ = (d, rem);
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(
    a: *const core::ffi::c_void,
    b: *const core::ffi::c_void,
    n: usize,
) -> i32 {
    let pa = a.cast::<u8>();
    let pb = b.cast::<u8>();
    let mut i = 0;
    while i < n {
        let av = unsafe { *pa.add(i) };
        let bv = unsafe { *pb.add(i) };
        if av != bv {
            return av as i32 - bv as i32;
        }
        i += 1;
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bcmp(
    a: *const core::ffi::c_void,
    b: *const core::ffi::c_void,
    n: usize,
) -> i32 {
    unsafe { memcmp(a, b, n) }
}
