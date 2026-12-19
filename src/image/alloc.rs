//! The global allocator. While an image is built, and in a runtime that carries one, allocations
//! come from the image's arena (`arena`), whose state is in the image header; otherwise, and when
//! the arena's range is exhausted, from the system allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use super::arena::Arena;
use super::layout::{QDATA_BASE, QDATA_RESERVE};

/// Whether `p` is in the image range: one subtraction and compare.
#[inline(always)]
pub fn in_image(p: *const u8) -> bool {
    (p as usize).wrapping_sub(QDATA_BASE) < QDATA_RESERVE
}

/// The calling thread's arena when it is a side thread (`side_thread`): its own range, so the
/// image's arena stays the one thread's that runs the image. Null on that thread.
#[thread_local]
static SIDE: Cell<*mut Arena> = Cell::new(std::ptr::null_mut());

/// The side thread's range (one side thread: the region compiler): its start, and its end.
static SIDE_BASE: AtomicUsize = AtomicUsize::new(0);
static SIDE_END: AtomicUsize = AtomicUsize::new(0);

/// The address space a side thread's arena reserves (pages are committed as touched).
#[cfg(feature = "clif")]
const SIDE_RESERVE: usize = 1 << 32;

/// Whether `p` is in the side thread's range.
#[inline(always)]
fn in_side(p: *const u8) -> bool {
    let base = SIDE_BASE.load(Ordering::Relaxed);
    (p as usize).wrapping_sub(base) < SIDE_END.load(Ordering::Relaxed).wrapping_sub(base)
}

/// Makes the calling thread the side thread: its blocks come from an arena of its own (the
/// system's when it cannot map one). Arena blocks of the image it drops are kept, and so are its
/// blocks other threads drop: each arena is its thread's alone.
#[cfg(feature = "clif")]
pub fn side_thread() {
    // SAFETY: an anonymous private mapping; nothing else refers to the range.
    let p = unsafe {
        libc::mmap(std::ptr::null_mut(), SIDE_RESERVE, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0)
    };
    if p == libc::MAP_FAILED {
        return;
    }
    let base = p as usize;
    let a = base as *mut Arena;
    // SAFETY: the range's first bytes hold the arena; the blocks follow it.
    unsafe { a.write(Arena::new((base + size_of::<Arena>()).next_multiple_of(64), base + SIDE_RESERVE)) };
    SIDE_BASE.store(base, Ordering::Relaxed);
    SIDE_END.store(base + SIDE_RESERVE, Ordering::Relaxed);
    SIDE.set(a);
}

pub struct ImageAlloc {
    /// The arena served from; null: the system allocator.
    arena: AtomicPtr<Arena>,
}

impl ImageAlloc {
    pub const fn new() -> ImageAlloc {
        ImageAlloc { arena: AtomicPtr::new(std::ptr::null_mut()) }
    }

    /// Serves later allocations from `arena` (null: from the system). Blocks of the image range
    /// freed while none is served are kept.
    pub fn serve(&self, arena: *mut Arena) {
        self.arena.store(arena, Ordering::Relaxed);
    }

    /// The arena's block for `l`, and whether it was recycled; null when there is none.
    #[inline(always)]
    fn arena_block(&self, l: Layout) -> (*mut u8, bool) {
        let side = SIDE.get();
        let a = if side.is_null() { self.arena.load(Ordering::Relaxed) } else { side };
        // SAFETY: a served arena is the image's, used by the one thread that runs it; a side
        // arena is its thread's.
        if a.is_null() { (std::ptr::null_mut(), false) } else { unsafe { (*a).alloc(l) } }
    }
}

impl Default for ImageAlloc {
    fn default() -> ImageAlloc {
        ImageAlloc::new()
    }
}

// SAFETY: arena blocks are aligned, in the mapped range and handed out once; blocks of the image
// range never reach `System`.
unsafe impl GlobalAlloc for ImageAlloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let (p, _) = self.arena_block(l);
        // SAFETY: the caller's layout, forwarded.
        if p.is_null() { unsafe { System.alloc(l) } } else { p }
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        match self.arena_block(l) {
            // SAFETY: as in `alloc`.
            (p, _) if p.is_null() => unsafe { System.alloc_zeroed(l) },
            // SAFETY: a recycled block of at least `l.size()` bytes; a bumped one is fresh zero pages.
            (p, true) => unsafe { p.write_bytes(0, l.size()); p },
            (p, false) => p,
        }
    }

    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let side = SIDE.get();
        if in_side(p) {
            if !side.is_null() {
                // SAFETY: a block of this thread's arena, given back once.
                unsafe { (*side).free(p, l) }
            }
            return;
        }
        if !in_image(p) {
            // SAFETY: a block of the system allocator with its layout.
            return unsafe { System.dealloc(p, l) };
        }
        let a = self.arena.load(Ordering::Relaxed);
        if !a.is_null() && side.is_null() {
            // SAFETY: an arena block, given back once.
            unsafe { (*a).free(p, l) }
        }
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        if (in_image(p) || in_side(p)) && Arena::fits(l, size) {
            return p;
        }
        if !in_image(p) && !in_side(p) && self.arena.load(Ordering::Relaxed).is_null() && SIDE.get().is_null() {
            // SAFETY: a block of the system allocator with its layout.
            return unsafe { System.realloc(p, l, size) };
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
