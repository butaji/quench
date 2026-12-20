//! The global allocator. While an image is built, and in a runtime that carries one, allocations
//! come from the image's arena (`arena`), whose state is in the image header; otherwise, and when
//! the arena's range is exhausted, from the system allocator.
//!
//! ```compile_fail
//! use ql::image::alloc::ImageAlloc;
//! let alloc = ImageAlloc::new();
//! alloc.serve(1usize as *mut ql::image::arena::Arena);
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicPtr, Ordering};

use super::arena::Arena;
use super::layout::{QDATA_BASE, QDATA_RESERVE};

/// Whether `p` is in the image range: one subtraction and compare.
#[inline(always)]
pub fn in_image(p: *const u8) -> bool {
    (p as usize).wrapping_sub(QDATA_BASE) < QDATA_RESERVE
}

/// Whether the calling thread is the region compiler (`system_thread`): its allocations come from
/// the system allocator, which returns what it frees and reuses it across sizes. The image's
/// arena is not its to touch: blocks of it that this thread drops are kept.
#[thread_local]
static SYSTEM: Cell<bool> = Cell::new(false);

/// Makes the calling thread one whose allocations come from the system allocator (see `SYSTEM`).
pub fn system_thread() {
    SYSTEM.set(true);
}

pub struct ImageAlloc<A = System> {
    fallback: A,
    /// The arena served from; null: the system allocator.
    arena: AtomicPtr<Arena>,
}

impl ImageAlloc {
    pub const fn new() -> ImageAlloc {
        Self::with_fallback(System)
    }
}

impl<A> ImageAlloc<A> {
    pub const fn with_fallback(fallback: A) -> Self {
        Self { fallback, arena: AtomicPtr::new(std::ptr::null_mut()) }
    }

    /// Serves later allocations from `arena` (null: from the system). Blocks of the image range
    /// freed while none is served are kept.
    pub(crate) fn serve(&self, arena: *mut Arena) {
        self.arena.store(arena, Ordering::Relaxed);
    }

    /// The arena's block for `l`, and whether it was recycled; null when there is none (or on the
    /// system thread).
    #[inline(always)]
    fn arena_block(&self, l: Layout) -> (*mut u8, bool) {
        let a = self.arena.load(Ordering::Relaxed);
        if a.is_null() || SYSTEM.get() {
            return (std::ptr::null_mut(), false);
        }
        // SAFETY: a served arena is the image's, used by the one thread that runs it.
        unsafe { (*a).alloc(l) }
    }
}

impl Default for ImageAlloc {
    fn default() -> ImageAlloc {
        ImageAlloc::new()
    }
}

// SAFETY: arena blocks are aligned, in the mapped range and handed out once; blocks of the image
// range never reach `System`.
unsafe impl<A: GlobalAlloc> GlobalAlloc for ImageAlloc<A> {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let (p, _) = self.arena_block(l);
        // SAFETY: the caller's layout, forwarded.
        if p.is_null() { unsafe { self.fallback.alloc(l) } } else { p }
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        match self.arena_block(l) {
            // SAFETY: as in `alloc`.
            (p, _) if p.is_null() => unsafe { self.fallback.alloc_zeroed(l) },
            // SAFETY: a recycled block of at least `l.size()` bytes; a bumped one is fresh zero pages.
            (p, true) => unsafe { p.write_bytes(0, l.size()); p },
            (p, false) => p,
        }
    }

    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if !in_image(p) {
            // SAFETY: a block of the system allocator with its layout.
            return unsafe { self.fallback.dealloc(p, l) };
        }
        let a = self.arena.load(Ordering::Relaxed);
        if !a.is_null() && !SYSTEM.get() {
            // SAFETY: an arena block, given back once.
            unsafe { (*a).free(p, l) }
        }
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        if !in_image(p) {
            // SAFETY: a block of the system allocator with its layout.
            return unsafe { self.fallback.realloc(p, l, size) };
        }
        if Arena::fits(l, size) {
            return p;
        }
        // SAFETY: `size` with the block's alignment is a valid layout (GlobalAlloc's contract).
        let q = unsafe { self.alloc(Layout::from_size_align_unchecked(size, l.align())) };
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
