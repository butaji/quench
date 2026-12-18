//! The global allocator that makes the process heap an image. While an image is being built every
//! allocation is bumped from the reserved `.qdata` range, so the heap the startup builds is one
//! block of memory at a fixed address; once built (and in a binary that maps one) the range is
//! immortal: its blocks are never freed and one that grows moves out to the system allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, Ordering};

use super::layout::{QDATA_BASE, QDATA_RESERVE};

/// Whether `p` is in the image range: one subtraction and compare.
#[inline(always)]
pub fn in_image(p: *const u8) -> bool {
    (p as usize).wrapping_sub(QDATA_BASE) < QDATA_RESERVE
}

pub struct ImageAlloc {
    /// Set while the startup heap is being built (`--image`): allocations bump in the range.
    building: AtomicBool,
    /// The next free address of the range while building.
    top: UnsafeCell<usize>,
}

// SAFETY: building is single-threaded (the snapshot runs on the main thread before any other
// starts); `top` is touched only while `building` is set.
unsafe impl Sync for ImageAlloc {}

impl ImageAlloc {
    pub const fn new() -> ImageAlloc {
        ImageAlloc { building: AtomicBool::new(false), top: UnsafeCell::new(0) }
    }

    /// Bumps every later allocation from `from` (inside the mapped range) until `stop`.
    pub fn start(&self, from: usize) {
        // SAFETY: single-threaded while building (see the Sync impl).
        unsafe { *self.top.get() = from };
        self.building.store(true, Ordering::Relaxed);
    }

    /// Ends the bump: the end of the range's used part.
    pub fn stop(&self) -> usize {
        self.building.store(false, Ordering::Relaxed);
        // SAFETY: as in `start`.
        unsafe { *self.top.get() }
    }

    fn bump(&self, l: Layout) -> *mut u8 {
        // SAFETY: as in `start`.
        let top = unsafe { &mut *self.top.get() };
        let at = top.next_multiple_of(l.align());
        assert!(at + l.size() <= QDATA_BASE + QDATA_RESERVE, "image: the .qdata reservation is full");
        *top = at + l.size();
        at as *mut u8
    }
}

impl Default for ImageAlloc {
    fn default() -> ImageAlloc {
        ImageAlloc::new()
    }
}

// SAFETY: bumped blocks are fresh, aligned and inside the mapped range (whose pages are zero);
// image blocks are never handed to `System`.
unsafe impl GlobalAlloc for ImageAlloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if self.building.load(Ordering::Relaxed) {
            return self.bump(l);
        }
        // SAFETY: the caller's layout, forwarded.
        unsafe { System.alloc(l) }
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if self.building.load(Ordering::Relaxed) {
            // The range is fresh anonymous memory and never reused: already zero.
            return self.bump(l);
        }
        // SAFETY: as in `alloc`.
        unsafe { System.alloc_zeroed(l) }
    }

    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if !in_image(p) {
            // SAFETY: a block of the system allocator with its layout.
            unsafe { System.dealloc(p, l) }
        }
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        if !in_image(p) && !self.building.load(Ordering::Relaxed) {
            // SAFETY: a block of the system allocator with its layout.
            return unsafe { System.realloc(p, l, size) };
        }
        // SAFETY: `size` with the block's alignment is a valid layout (GlobalAlloc's contract).
        let new_layout = unsafe { Layout::from_size_align_unchecked(size, l.align()) };
        // SAFETY: as in `alloc`.
        let q = unsafe { self.alloc(new_layout) };
        if !q.is_null() {
            // SAFETY: both blocks hold at least the smaller size; they do not overlap.
            unsafe {
                std::ptr::copy_nonoverlapping(p, q, l.size().min(size));
                self.dealloc(p, l);
            }
        }
        q
    }
}
