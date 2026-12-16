//! The address-space primitives: anonymous and fixed-address mappings, the range test and the
//! bump cursor that every reservation of this allocator goes through.

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Outside Linux the zero flag leaves a fixed address a hint (`fixed` then releases the mapping).
#[cfg(target_os = "linux")]
const MAP_FIXED_NOREPLACE: libc::c_int = libc::MAP_FIXED_NOREPLACE;
#[cfg(not(target_os = "linux"))]
const MAP_FIXED_NOREPLACE: libc::c_int = 0;

/// An anonymous private mapping at a kernel-chosen address (`MAP_FAILED` as `mmap` answers).
///
/// # Safety
/// As `libc::mmap` with a null hint: the mapping aliases nothing the process holds.
pub(crate) unsafe fn anon(len: usize, prot: libc::c_int, flags: libc::c_int) -> *mut c_void {
    // SAFETY: the caller's contract.
    unsafe {
        libc::mmap(
            ptr::null_mut(),
            len,
            prot,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | flags,
            -1,
            0,
        )
    }
}

/// An anonymous private mapping at `addr`, never over anything mapped. True when the kernel
/// granted exactly `addr`; otherwise a mapping it made elsewhere is released.
///
/// # Safety
/// `flags` must not contain `MAP_FIXED`; otherwise as `anon`.
pub(crate) unsafe fn fixed(addr: usize, len: usize, prot: libc::c_int, flags: libc::c_int) -> bool {
    // SAFETY: `MAP_FIXED_NOREPLACE` maps only where nothing is mapped.
    let mapped = unsafe {
        libc::mmap(
            addr as *mut c_void,
            len,
            prot,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | flags | MAP_FIXED_NOREPLACE,
            -1,
            0,
        )
    };
    if mapped as usize == addr {
        return true;
    }
    if mapped != libc::MAP_FAILED {
        // SAFETY: the mapping just made, which nothing names yet.
        unsafe { libc::munmap(mapped, len) };
    }
    false
}

/// The address range `[base, base + len)`.
#[derive(Clone, Copy)]
pub(crate) struct Span {
    base: usize,
    len: usize,
}

impl Span {
    pub(crate) const fn new(base: usize, len: usize) -> Self {
        Self { base, len }
    }

    pub(crate) const fn end(self) -> usize {
        self.base + self.len
    }

    /// Whether `block` lies in the range: one compare.
    #[inline(always)]
    pub(crate) fn contains(self, block: *const u8) -> bool {
        (block as usize).wrapping_sub(self.base) < self.len
    }
}

/// Bumps `cursor` past a block of `size` bytes at a multiple of `align` that ends by `end`,
/// returning its start; the cursor moves only on success.
pub(crate) fn bump(cursor: &AtomicUsize, align: usize, size: usize, end: usize) -> Option<usize> {
    let mut top = cursor.load(Ordering::Relaxed);
    loop {
        let start = top.next_multiple_of(align);
        let block_end = start.checked_add(size)?;
        if block_end > end {
            return None;
        }
        match cursor.compare_exchange_weak(top, block_end, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return Some(start),
            Err(seen) => top = seen,
        }
    }
}
