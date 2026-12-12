//! Executable/data memory mappings for in-process residual execution (`memory`).
//!
//! Apple targets separate executable/read-only `MAP_JIT` pages from writable data pages so
//! `pthread_jit_write_protect_np(1)` seals code while data remains writable. Other Unix targets
//! use one anonymous mapping re-protected to `PROT_READ | PROT_EXEC` with a `PROT_READ |
//! PROT_WRITE` sub-range for writable records.

use quench_runtime::vm::jit_backend::code_memory::{flush_icache, page_bytes};
#[cfg(not(target_vendor = "apple"))]
use std::ops::Range;

/// Sizes and writable span of a laid-out residual mapping.
pub(super) struct MappingPlan {
    pub(super) exec_size: usize,
    #[cfg(target_vendor = "apple")]
    pub(super) writable_size: usize,
    #[cfg(not(target_vendor = "apple"))]
    pub(super) writable_range: Range<usize>,
}

/// Live executable and data mappings for an in-process residual run. Unmapped on drop unless
/// `populate` seals and retains the mapping for the process's lifetime.
#[cfg(target_vendor = "apple")]
pub(super) struct Mapping {
    exec: *mut u8,
    exec_len: usize,
    data: *mut u8,
    data_len: usize,
}

#[cfg(target_vendor = "apple")]
impl Mapping {
    pub(super) fn new(plan: &MappingPlan) -> Result<Self, String> {
        let page = page_bytes();
        let exec_len = plan.exec_size.max(1).next_multiple_of(page);
        let exec = mmap_apple_jit(exec_len)?;
        let (data, data_len) = allocate_apple_data(exec, exec_len, plan.writable_size, page);
        if plan.writable_size > 0 && data.is_null() {
            // SAFETY: `exec` was mapped above and nothing references it yet.
            unsafe { libc::munmap(exec.cast(), exec_len) };
            return Err("no memory for the program's writable data".into());
        }
        Ok(Self {
            exec,
            exec_len,
            data,
            data_len,
        })
    }

    pub(super) fn populate(
        mut self,
        code_end: usize,
        fill: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        quench_runtime::vm::jit_backend::code_memory::with_jit_write_access(|| fill(&mut self))?;
        flush_icache(self.exec, code_end);
        std::mem::forget(self);
        Ok(())
    }

    pub(super) fn address(&self, writable: bool, offset: usize) -> u64 {
        let base = if writable { self.data } else { self.exec };
        base as u64 + offset as u64
    }

    pub(super) fn write(&self, writable: bool, offset: usize, bytes: &[u8]) {
        let base = if writable { self.data } else { self.exec };
        // SAFETY: callers place every write within the mapped region.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), base.add(offset), bytes.len()) };
    }

    pub(super) fn code_slice_mut(&mut self, len: usize) -> &mut [u8] {
        // SAFETY: `len <= self.exec_len` and `populate` holds exclusive write access.
        unsafe { std::slice::from_raw_parts_mut(self.exec, len) }
    }
}

#[cfg(target_vendor = "apple")]
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: `exec` and non-null `data` belong solely to this unfinished mapping.
        unsafe {
            libc::munmap(self.exec.cast(), self.exec_len);
            if !self.data.is_null() {
                libc::munmap(self.data.cast(), self.data_len);
            }
        }
    }
}

#[cfg(target_vendor = "apple")]
fn mmap_apple_jit(len: usize) -> Result<*mut u8, String> {
    // SAFETY: private anonymous `MAP_JIT` mapping of non-zero page-aligned `len`.
    let base = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
            libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_JIT,
            -1,
            0,
        )
    };
    if base == libc::MAP_FAILED {
        return Err("no memory for the program's code".into());
    }
    Ok(base.cast())
}

#[cfg(target_vendor = "apple")]
fn allocate_apple_data(
    exec: *mut u8,
    exec_len: usize,
    writable_size: usize,
    page: usize,
) -> (*mut u8, usize) {
    if writable_size == 0 {
        return (std::ptr::null_mut(), 0);
    }
    let data_len = writable_size.next_multiple_of(page);
    // Hint adjacent to `exec` so 32-bit PC-relative page offsets (`adrp`) reach writable data.
    // SAFETY: `exec.add(exec_len)` is only a non-fixed kernel address hint.
    let map = |at: *mut libc::c_void| unsafe {
        libc::mmap(
            at,
            data_len,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    let hinted = map(unsafe { exec.add(exec_len).cast() });
    let data = if hinted == libc::MAP_FAILED {
        map(std::ptr::null_mut())
    } else {
        hinted
    };
    if data == libc::MAP_FAILED {
        (std::ptr::null_mut(), 0)
    } else {
        (data.cast(), data_len)
    }
}

/// Where x86-64 Linux images try to map within 2 GiB of the non-PIE executable (`0x20_0000`) and
/// clear of its `brk` heap.
#[cfg(not(target_vendor = "apple"))]
const IMAGE_BASE: usize = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    0x6000_0000
} else {
    0
};

#[cfg(all(target_os = "linux", not(target_vendor = "apple")))]
const MAP_FIXED_NOREPLACE: i32 = libc::MAP_FIXED_NOREPLACE;
#[cfg(all(not(target_os = "linux"), not(target_vendor = "apple")))]
const MAP_FIXED_NOREPLACE: i32 = 0;

/// Live single mapping on non-Apple Unix platforms.
#[cfg(not(target_vendor = "apple"))]
pub(super) struct Mapping {
    base: *mut u8,
    size: usize,
    writable: Range<usize>,
}

#[cfg(not(target_vendor = "apple"))]
impl Mapping {
    pub(super) fn new(plan: &MappingPlan) -> Result<Self, String> {
        let size = plan.exec_size.max(1);
        let map = |at: usize, fixed: i32| unsafe {
            libc::mmap(
                at as *mut libc::c_void,
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | fixed,
                -1,
                0,
            )
        };
        let base = if IMAGE_BASE != 0 {
            match map(IMAGE_BASE, MAP_FIXED_NOREPLACE) {
                libc::MAP_FAILED => map(0, 0),
                mapped => mapped,
            }
        } else {
            map(0, 0)
        };
        if base == libc::MAP_FAILED {
            return Err("no memory for the program's code".into());
        }
        Ok(Self {
            base: base.cast(),
            size,
            writable: plan.writable_range.clone(),
        })
    }

    pub(super) fn populate(
        mut self,
        code_end: usize,
        fill: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        fill(&mut self)?;
        self.seal()?;
        flush_icache(self.base, code_end);
        std::mem::forget(self);
        Ok(())
    }

    pub(super) fn address(&self, _writable: bool, offset: usize) -> u64 {
        self.base as u64 + offset as u64
    }

    pub(super) fn write(&self, _writable: bool, offset: usize, bytes: &[u8]) {
        // SAFETY: callers place every write within the mapped region while writable.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.base.add(offset), bytes.len())
        };
    }

    pub(super) fn code_slice_mut(&mut self, len: usize) -> &mut [u8] {
        // SAFETY: `len <= self.size` and `populate` holds exclusive write access.
        unsafe { std::slice::from_raw_parts_mut(self.base, len) }
    }

    fn seal(&self) -> Result<(), String> {
        // SAFETY: `self.base..self.base + self.size` and its page-aligned writable tail belong solely here.
        let sealed = unsafe {
            libc::mprotect(
                self.base.cast(),
                self.size,
                libc::PROT_READ | libc::PROT_EXEC,
            )
        } == 0
            && (self.writable.is_empty()
                || unsafe {
                    libc::mprotect(
                        self.base.add(self.writable.start).cast(),
                        self.writable.len(),
                        libc::PROT_READ | libc::PROT_WRITE,
                    )
                } == 0);
        if sealed {
            Ok(())
        } else {
            Err("the program's code cannot be made executable".into())
        }
    }
}

#[cfg(not(target_vendor = "apple"))]
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: `self.base` belongs solely to this unfinished mapping.
        unsafe { libc::munmap(self.base.cast(), self.size) };
    }
}
