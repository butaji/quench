//! The native stack of composed calls: a call composes (`Vm::run`) as a native call, so Lua calls
//! nest as deep on the native stack. Past a stack's floor the callee runs on a new segment
//! (`Segment`), so only the Lua stack bounds the depth; the margin below a floor is what natives
//! and nested Rust calls may still use.

use std::cell::Cell;
use std::ffi::c_void;

/// What the code below the floor may still use.
const MARGIN: usize = 1 << 20;

thread_local! {
    static FLOOR: Cell<usize> = const { Cell::new(0) };
}

/// The lowest address a composed call may run at on this thread.
pub fn floor() -> usize {
    FLOOR.with(|f| {
        if f.get() == 0 {
            f.set(low() + MARGIN);
        }
        f.get()
    })
}

#[cfg(target_os = "linux")]
fn low() -> usize {
    unsafe extern "C" {
        fn pthread_self() -> usize;
        fn pthread_getattr_np(thread: usize, attr: *mut c_void) -> i32;
        fn pthread_attr_getstack(attr: *const c_void, addr: *mut *mut c_void, size: *mut usize) -> i32;
        fn pthread_attr_destroy(attr: *mut c_void) -> i32;
    }
    // An opaque `pthread_attr_t`: no libc lays one out larger.
    let mut attr = [0u64; 16];
    let (mut addr, mut size) = (std::ptr::null_mut(), 0usize);
    // SAFETY: the attributes of the running thread, read into a buffer large enough, then freed.
    unsafe {
        let a = attr.as_mut_ptr().cast::<c_void>();
        assert_eq!(pthread_getattr_np(pthread_self(), a), 0, "the thread's stack");
        assert_eq!(pthread_attr_getstack(a, &mut addr, &mut size), 0, "the thread's stack");
        pthread_attr_destroy(a);
    }
    addr as usize
}

#[cfg(target_os = "macos")]
fn low() -> usize {
    unsafe extern "C" {
        fn pthread_self() -> usize;
        fn pthread_get_stackaddr_np(thread: usize) -> *mut c_void;
        fn pthread_get_stacksize_np(thread: usize) -> usize;
    }
    // SAFETY: the running thread's own stack bounds (its top and size).
    unsafe {
        let t = pthread_self();
        pthread_get_stackaddr_np(t) as usize - pthread_get_stacksize_np(t)
    }
}

/// What one stack segment holds: about a hundred thousand composed calls.
const SEGMENT: usize = 16 << 20;

/// A segment of native stack, mapped on first need and kept: its pages become resident only as
/// deep as calls reach.
#[derive(Clone, Copy)]
pub struct Segment {
    low: usize,
}

impl Segment {
    pub fn new() -> Segment {
        use crate::image::snapshot::{MAP_ANONYMOUS, MAP_PRIVATE, PROT_READ, PROT_WRITE, mmap};
        #[cfg(target_os = "linux")]
        let flags = MAP_PRIVATE | MAP_ANONYMOUS | crate::image::snapshot::MAP_NORESERVE;
        #[cfg(target_os = "macos")]
        let flags = MAP_PRIVATE | MAP_ANONYMOUS;
        // SAFETY: a fresh private anonymous mapping.
        let p = unsafe { mmap(std::ptr::null_mut(), SEGMENT, PROT_READ | PROT_WRITE, flags, -1, 0) };
        assert!(p as isize != -1, "a native stack segment");
        Segment { low: p as usize }
    }

    /// The floor of composed calls running on it.
    pub fn floor(&self) -> usize {
        self.low + MARGIN
    }

    /// Runs `f` with this segment as its native stack.
    pub fn run(&self, f: &mut dyn FnMut()) {
        extern "C" fn enter(ctx: *mut c_void) {
            // SAFETY: `ctx` is the closure `run` passes, alive across the switch.
            let f = unsafe { &mut *ctx.cast::<&mut dyn FnMut()>() };
            f();
        }
        let mut f = f;
        let ctx = (&raw mut f).cast::<c_void>();
        let top = self.low + SEGMENT;
        // SAFETY: the segment is mapped and unused; the old stack pointer is kept in a callee-saved
        // register across the call and restored after it.
        unsafe { switch(top, enter, ctx) }
    }
}

#[cfg(target_arch = "x86_64")]
unsafe fn switch(top: usize, f: extern "C" fn(*mut c_void), ctx: *mut c_void) {
    // SAFETY: as `Segment::run`.
    unsafe {
        std::arch::asm!(
            "mov r12, rsp",
            "mov rsp, {top}",
            "call {f}",
            "mov rsp, r12",
            top = in(reg) top,
            f = in(reg) f,
            in("rdi") ctx,
            out("r12") _,
            clobber_abi("C"),
        );
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn switch(top: usize, f: extern "C" fn(*mut c_void), ctx: *mut c_void) {
    // SAFETY: as `Segment::run`.
    unsafe {
        std::arch::asm!(
            "mov x20, sp",
            "mov sp, {top}",
            "blr {f}",
            "mov sp, x20",
            top = in(reg) top,
            f = in(reg) f,
            in("x0") ctx,
            out("x20") _,
            clobber_abi("C"),
        );
    }
}
