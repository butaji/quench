//! The operating-system side of the code zone: reserving a region, keeping it W^X, releasing
//! a span's pages, and making freshly written code visible to instruction fetch.
//!
//! Linux maps each region twice over the same shared pages: a read+write view the compiler
//! writes through and a read+execute view the code runs from, so no page is ever re-protected
//! while another thread may be running code on it. Darwin maps one `MAP_JIT` region and flips
//! only the writing thread to write access for the duration of a fill.

#[allow(unused_imports)]
use crate::ext_traits::*;
pub(crate) use quench_runtime::vm::engine_types::Views;
/// The hints tried, one span apart, when a near free span is searched for.
#[cfg(target_os = "linux")]
const NEAR_TEXT_STEPS: usize = 16;

#[quench_macros::ext(ViewsOps1)]
impl Views {
    /// The writable address of `exec + offset`.
    pub(crate) fn writer(&self, offset: usize) -> *mut u8 {
        self.write.wrapping_add(offset)
    }
}

#[cfg(target_os = "linux")]
#[quench_macros::ext(ViewsOps2)]
impl Views {
    /// Reserves `bytes` (a multiple of the page size) as two views of one shared region.
    /// Pages are committed by first touch and charged nothing before it.
    pub(crate) fn reserve(bytes: usize) -> Result<Self, String> {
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
        let Ok(exec) = Self::reserve_exec_alias(write, bytes, near) else {
            // SAFETY: the mapping created above, not yet shared.
            unsafe { libc::munmap(write, bytes) };
            return Err("code region alias failed".into());
        };
        Ok(Self {
            exec: exec.cast(),
            write: write.cast(),
        })
    }

    fn reserve_exec_alias(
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
    pub(crate) fn release(&self, offset: usize, bytes: usize) {
        // SAFETY: a page-aligned range of this region's shared pages, which no live code uses.
        unsafe { libc::madvise(self.writer(offset).cast(), bytes, libc::MADV_REMOVE) };
    }

    /// Runs `fill` with write access to the writable view.
    pub(crate) fn writing<T>(fill: impl FnOnce() -> T) -> T {
        fill()
    }

    /// Unmaps the written pages from the writable view once code is published, so each
    /// resident code page is counted once (through the executable view). The shared pages
    /// keep their contents.
    pub(crate) fn retire_writer(&self, offset: usize, bytes: usize) {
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
    pub(crate) fn reserve(bytes: usize) -> Result<Self, String> {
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

    pub(crate) fn release(&self, offset: usize, bytes: usize) {
        // SAFETY: a page-aligned range of this region, which no live code uses.
        unsafe { libc::madvise(self.writer(offset).cast(), bytes, libc::MADV_FREE) };
    }

    /// Runs `fill` with this thread's view of JIT memory writable; other threads keep
    /// executing.
    pub(crate) fn writing<T>(fill: impl FnOnce() -> T) -> T {
        quench_runtime::vm::jit_backend::code_memory::with_jit_write_access(fill)
    }

    pub(crate) fn retire_writer(&self, _: usize, _: usize) {}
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

pub(crate) use quench_runtime::vm::jit_backend::code_memory::{flush_icache, page_bytes};
