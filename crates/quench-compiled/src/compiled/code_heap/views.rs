//! The operating-system side of the code zone: reserving a region, keeping it W^X, releasing
//! a span's pages, and making freshly written code visible to instruction fetch.
//!
//! Linux maps each region twice over the same shared pages: a read+write view the compiler
//! writes through and a read+execute view the code runs from, so no page is ever re-protected
//! while another thread may be running code on it. Darwin maps one `MAP_JIT` region and flips
//! only the writing thread to write access for the duration of a fill.

#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
pub use quench_runtime::vm::engine_types::Views;
/// The hints tried, one span apart, when a near free span is searched for.
#[cfg(target_os = "linux")]
const NEAR_TEXT_STEPS: usize = 16;

#[quench_macros::ext(ViewsOps1)]
impl Views {
    /// The writable address of `exec + offset`.
    pub fn writer(&self, offset: usize) -> *mut u8 {
        self.write.wrapping_add(offset)
    }
}

#[cfg(target_os = "linux")]
#[quench_macros::ext(ViewsOps2)]
impl Views {
    /// Reserves `bytes` (a multiple of the page size) as two views of one shared region.
    /// Pages are committed by first touch and charged nothing before it.
    pub fn reserve(bytes: usize) -> Result<Self, String> {
        // SAFETY: a fresh shared anonymous mapping; the result is checked.
        let write = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                -1,
                0,
            )
        };
        if write == libc::MAP_FAILED {
            return Err("code region reservation failed".into());
        }
        // The executable view sits within a rel32 displacement of the executable's own code, so a
        // body's PC-relative call or load of a helper or static (an image's REL32 hole, a stencil's
        // call) reaches it: a non-PIE executable's text is near address zero, an anonymous mapping near the top.
        let near = Self::near_text(bytes);
        // SAFETY: `write` is the mapping created above, `bytes` long; `near` is the placeholder site.
        let Ok(exec) = (unsafe { Self::reserve_exec_alias(write, bytes, near) }) else {
            // SAFETY: the mapping created above, not yet shared.
            unsafe { libc::munmap(write, bytes) };
            return Err("code region alias failed".into());
        };
        Ok(Self {
            exec: exec.cast(),
            write: write.cast(),
        })
    }

    unsafe fn reserve_exec_alias(
        write: *mut libc::c_void,
        bytes: usize,
        near: Option<*mut libc::c_void>,
    ) -> Result<*mut libc::c_void, ()> {
        // SAFETY: an old size of zero on a shared mapping maps the same pages a second time, over the placeholder if any.
        let mut exec = unsafe {
            match near {
                Some(at) => libc::mremap(
                    write,
                    0,
                    bytes,
                    libc::MREMAP_MAYMOVE | libc::MREMAP_FIXED,
                    at,
                ),
                None => libc::mremap(write, 0, bytes, libc::MREMAP_MAYMOVE),
            }
        };
        if exec == libc::MAP_FAILED {
            // Valgrind rejects an old size of zero (EINVAL), which left every body without
            // code memory: alias through a memfd instead, from which both views map.
            // SAFETY: a fresh memfd sized to the region; the result is checked.
            exec = unsafe { Self::alias_through_memfd(write, bytes, near) };
        }
        if exec == libc::MAP_FAILED {
            if let Some(at) = near {
                // SAFETY: the placeholder created above, unused after alias failure.
                unsafe { libc::munmap(at, bytes) };
            }
            return Err(());
        }
        // SAFETY: the alias just created, `bytes` long.
        if unsafe { libc::mprotect(exec, bytes, libc::PROT_READ | libc::PROT_EXEC) } != 0 {
            // SAFETY: the executable mapping created above.
            unsafe { libc::munmap(exec, bytes) };
            return Err(());
        }
        Ok(exec)
    }

    /// A free span of `bytes` within a rel32 displacement of this executable's code, reserved
    /// inaccessible for the executable view to replace (`MREMAP_FIXED`); `None` where the system
    /// grants none there, and the view goes wherever the system places it.
    fn near_text(bytes: usize) -> Option<*mut libc::c_void> {
        const REACH: usize = 1 << 31;
        const START: usize = 512 << 20;
        const ALIGN: usize = 2 << 20;
        let anchor = Self::reserve as fn(usize) -> Result<Self, String> as usize;
        let span = bytes.next_multiple_of(ALIGN);
        (0..NEAR_TEXT_STEPS).find_map(|step| {
            let hint = (anchor + START + step * span).next_multiple_of(ALIGN);
            // SAFETY: a fresh private inaccessible mapping at a hint, not fixed: it never replaces one; the result is checked.
            let at = unsafe {
                libc::mmap(
                    hint as *mut libc::c_void,
                    bytes,
                    libc::PROT_NONE,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                    -1,
                    0,
                )
            };
            if at == libc::MAP_FAILED {
                return None;
            }
            let end = at as usize + bytes;
            if end.abs_diff(anchor) < REACH && (at as usize).abs_diff(anchor) < REACH {
                return Some(at);
            }
            // SAFETY: the mapping just made, out of reach.
            unsafe { libc::munmap(at, bytes) };
            None
        })
    }

    /// Replaces the anonymous writable mapping at `write` with a memfd-backed one and maps the
    /// same file a second time for execution. `MAP_FAILED` on any failure.
    ///
    /// # Safety
    /// `write` is a mapping of `bytes` bytes owned by the caller and not yet shared; `near`, if any, the
    /// caller's placeholder of `bytes` bytes (`near_text`), which the executable view replaces.
    unsafe fn alias_through_memfd(
        write: *mut libc::c_void,
        bytes: usize,
        near: Option<*mut libc::c_void>,
    ) -> *mut libc::c_void {
        // SAFETY: plain system calls on the descriptor created here, which is closed on exit.
        unsafe {
            let fd = libc::memfd_create(c"quench-code".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return libc::MAP_FAILED;
            }
            let alias = if libc::ftruncate(fd, bytes as libc::off_t) == 0
                && libc::mmap(
                    write,
                    bytes,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED | libc::MAP_FIXED | libc::MAP_NORESERVE,
                    fd,
                    0,
                ) == write
            {
                Self::map_exec_alias(fd, bytes, near)
            } else {
                libc::MAP_FAILED
            };
            libc::close(fd);
            alias
        }
    }

    /// The executable view of the memfd `fd`, `bytes` long: mapped over the placeholder `near` where one was reserved.
    ///
    /// # Safety
    /// `fd` is a memfd of `bytes` bytes, and `near`, if any, a placeholder of `bytes` bytes that this view replaces.
    unsafe fn map_exec_alias(
        fd: libc::c_int,
        bytes: usize,
        near: Option<*mut libc::c_void>,
    ) -> *mut libc::c_void {
        // SAFETY: the contract above; the caller checks the result against `MAP_FAILED`.
        unsafe {
            libc::mmap(
                near.unwrap_or(std::ptr::null_mut()),
                bytes,
                libc::PROT_READ | libc::PROT_EXEC,
                libc::MAP_SHARED
                    | libc::MAP_NORESERVE
                    | if near.is_some() { libc::MAP_FIXED } else { 0 },
                fd,
                0,
            )
        }
    }

    /// Returns the pages of `[offset, offset + bytes)` to the system; both views read zero.
    pub fn release(&self, offset: usize, bytes: usize) {
        // SAFETY: a page-aligned range of this region's shared pages, which no live code uses.
        unsafe { libc::madvise(self.writer(offset).cast(), bytes, libc::MADV_REMOVE) };
    }

    /// Runs `fill` with write access to the writable view.
    pub fn writing<T>(fill: impl FnOnce() -> T) -> T {
        fill()
    }

    /// Unmaps the written pages from the writable view once code is published, so each
    /// resident code page is counted once (through the executable view). The shared pages
    /// keep their contents.
    pub fn retire_writer(&self, offset: usize, bytes: usize) {
        let (start, length) = page_span(offset, bytes);
        // SAFETY: page-aligned writable-view range; `DONTNEED` on shared pages drops only
        // this view's page-table entries.
        unsafe { libc::madvise(self.writer(start).cast(), length, libc::MADV_DONTNEED) };
    }
}

#[cfg(target_vendor = "apple")]
#[quench_macros::ext(ViewsOps3)]
impl Views {
    /// Reserves `bytes` as one `MAP_JIT` region; each thread sees it executable until it
    /// opens a write window.
    pub fn reserve(bytes: usize) -> Result<Self, String> {
        // SAFETY: a fresh private JIT mapping; the result is checked.
        let exec = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                bytes,
                libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
                libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_JIT,
                -1,
                0,
            )
        };
        if exec == libc::MAP_FAILED {
            return Err("code region reservation failed".into());
        }
        Ok(Self {
            exec: exec.cast(),
            write: exec.cast(),
        })
    }

    pub fn release(&self, offset: usize, bytes: usize) {
        // SAFETY: a page-aligned range of this region, which no live code uses.
        unsafe { libc::madvise(self.writer(offset).cast(), bytes, libc::MADV_FREE) };
    }

    /// Runs `fill` with this thread's view of JIT memory writable; other threads keep
    /// executing.
    pub fn writing<T>(fill: impl FnOnce() -> T) -> T {
        struct WriteProtectGuard;
        impl Drop for WriteProtectGuard {
            fn drop(&mut self) {
                // SAFETY: restores this thread's JIT write protection on return or unwind.
                unsafe { libc::pthread_jit_write_protect_np(1) };
            }
        }
        // SAFETY: toggles only this thread's JIT write protection, restored below.
        unsafe { libc::pthread_jit_write_protect_np(0) };
        let _guard = WriteProtectGuard;
        fill()
    }

    pub fn retire_writer(&self, _: usize, _: usize) {}
}

#[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
compile_error!("the code zone needs a W^X mapping scheme for this operating system");

#[cfg(target_os = "linux")]
/// The page-aligned span covering `[offset, offset + bytes)`.
fn page_span(offset: usize, bytes: usize) -> (usize, usize) {
    let page = page_bytes();
    let start = offset - offset % page;
    (start, (offset + bytes).next_multiple_of(page) - start)
}

/// The system page size, which every region and chunk is a multiple of.
pub fn page_bytes() -> usize {
    struct PageSize;

    impl quench_stack::lazy::Block for PageSize {
        type Source = ();
        type Ready = usize;
        type Ctx<'c> = ();
        type Error = std::convert::Infallible;

        fn materialize((): &(), (): ()) -> Result<usize, Self::Error> {
            // SAFETY: `sysconf` has no preconditions.
            Ok(usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).expect("page size"))
        }
    }

    static PAGE: quench_stack::lazy::SharedLazy<PageSize> = quench_stack::lazy::SharedLazy::new(());
    *PAGE
        .demand(())
        .unwrap_or_else(|never| match *never {})
}

/// Makes `bytes` just written at `code` visible to instruction fetch on this core. Data and
/// instruction caches are coherent on x86-64; on AArch64 a reused block may hold stale
/// instructions until its lines are cleaned to the point of unification and invalidated.
///
/// Why x86-64 needs no flush for an immediate patched in place through the write view. The two
/// views alias the same physical pages, and x86 instruction fetch is coherent with stores by
/// physical address, so a store through the write mapping invalidates any stale copy of that
/// line in the fetching core's pipeline and instruction cache (Intel SDM vol. 3, 8.1.3 on
/// self-modifying and cross-modifying code; AMD APM vol. 2, 7.6.1). The serializing instruction
/// that section asks for protects a *different* core executing the bytes while they change.
/// A patch here is made by the one thread that runs the body, while the body is not running (the
/// miss helper runs between the leave and the next entry, which is an indirect call), so no
/// core can be mid-fetch of the patched bytes, and the entry's call and return serialize
/// speculation past them. Only immediates are patched, never an opcode or a length. AArch64 has
/// split caches: it cleans the data line and invalidates the instruction line (below).
pub fn flush_icache(code: *mut u8, bytes: usize) {
    #[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
    {
        unsafe extern "C" {
            fn sys_icache_invalidate(start: *mut std::ffi::c_void, len: usize);
        }
        // SAFETY: the executable range just filled.
        unsafe { sys_icache_invalidate(code.cast(), bytes) };
    }
    #[cfg(all(target_arch = "aarch64", not(target_vendor = "apple")))]
    aarch64::flush(code as usize, bytes);
    #[cfg(not(target_arch = "aarch64"))]
    let _ = (code, bytes);
}

#[cfg(all(target_arch = "aarch64", not(target_vendor = "apple")))]
mod aarch64 {
    /// `CTR_EL0` encodes each cache's line size as log2 of its words.
    const DMIN_LINE_SHIFT: u64 = 16;
    const LINE_FIELD_MASK: u64 = 0xf;
    /// Bytes in the words `CTR_EL0` counts a line in.
    const CTR_WORD_BYTES: usize = 4;

    pub fn flush(start: usize, bytes: usize) {
        let ctr: u64;
        // SAFETY: `CTR_EL0` is readable at EL0 on Linux.
        unsafe { core::arch::asm!("mrs {}, ctr_el0", out(reg) ctr) };
        let data_line = CTR_WORD_BYTES << ((ctr >> DMIN_LINE_SHIFT) & LINE_FIELD_MASK);
        let instruction_line = CTR_WORD_BYTES << (ctr & LINE_FIELD_MASK);
        let end = start + bytes;
        for line in (start & !(data_line - 1)..end).step_by(data_line) {
            // SAFETY: cleans a readable line of the executable view.
            unsafe { core::arch::asm!("dc cvau, {}", in(reg) line) };
        }
        // SAFETY: barriers have no operands.
        unsafe { core::arch::asm!("dsb ish") };
        for line in (start & !(instruction_line - 1)..end).step_by(instruction_line) {
            // SAFETY: invalidates instruction lines of the executable view.
            unsafe { core::arch::asm!("ic ivau, {}", in(reg) line) };
        }
        // SAFETY: as above.
        unsafe { core::arch::asm!("dsb ish", "isb") };
    }
}
