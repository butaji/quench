//! Quench's small-object allocator.
//!
//! The runtime frees most of its small allocations in bulk when the collector sweeps dead
//! cells (element vectors, string units, environment slots, boxed cell payloads) and
//! allocates the same sizes again right after. A general-purpose allocator pays for size
//! search, coalescing and consolidation on each of those calls. Here every small size
//! class has its own pages, and a free is one push onto its page's free list.
//!
//! Three places serve a request, by size:
//!
//! - Small requests (at most `MAX_SMALL_BYTES`, alignment at most `GRANULE_BYTES`) take a
//!   block of their size class, as described below.
//! - Larger requests up to 32 MiB take a power-of-two block from a buddy arena (`buddy`): the
//!   compile arena (`scratch::SCRATCH`) for a thread that adopted it, else the general arena
//!   (`large::GENERAL`), which serves every thread.
//! - Larger still take a direct mapping of their own (`large`), unmapped when freed.
//!
//! Layout: address space is reserved in `CHUNK_BYTES` chunks and faulted page by page, so
//! untouched pages are never resident. A `PAGE_BYTES` page holds one size class behind a
//! header. A page that becomes empty returns to a pool any class can take, so freed memory
//! is not stranded in one class. Pages are small (one base page) to keep the per-class
//! floor small: a heap touches at most one partly used page per class. Every chunk comes from
//! one reservation made once per process (at most `REGION_BYTES`, halved until the host grants
//! it), so whether a block is a small-class block is one address-range compare (`owns`). A
//! free goes to whichever place holds the block. Until `QuenchAlloc::enable`, every request
//! goes to the system allocator, which also frees and reallocates the blocks it made.
//!
//! Threads: each thread allocates from its own heap, so neither path takes a lock or an
//! atomic read-modify-write. A page belongs to the heap that took it (`Page::owner`); a
//! free on another thread pushes the block onto the page's `remote_free` list and queues the
//! page on its owner's `remote_pages` once, and the owner merges those blocks in its slow
//! path. A thread's heap outlives the thread: at exit it is abandoned, pages and all, and
//! the next new thread adopts it. Allocation on a thread whose heap is already gone (late
//! thread-exit destructors) uses one shared heap behind a lock.

mod dump;
mod fixed_space;
mod fixed_thread;
mod span;
pub use dump::{DUMP_BASE, align_dump_phase, begin_dump, end_dump, owns_dump};
pub use fixed_thread::run_fixed as run_on_fixed_stack;
mod buddy;
mod large;
mod release;
mod scratch;
pub use fixed_space::map_anonymous;
pub use scratch::{
    adopt as adopt_scratch_thread, adopted as scratch_thread_adopted, leave as leave_scratch_thread,
    release_phase as release_scratch_phase,
};
use buddy::BuddyArena;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

mod filing;
mod heap_methods;
mod region;
mod remote;
mod thread_heap;
use filing::PageState;
use region::*;
pub use region::{owns, release_all_empty_pages, release_empty_pages};
use remote::{free_remote, is_quiescent};
use thread_heap::*;

/// One allocator page: the unit a size class takes and returns.
pub const PAGE_BYTES: usize = 4096;
/// Block alignment and the step between the smallest size classes.
pub const GRANULE_BYTES: usize = 16;
/// The largest request served from size classes.
pub const MAX_SMALL_BYTES: usize = 1024;
/// Address space a heap takes at a time; pages are faulted in only when first used.
const CHUNK_BYTES: usize = 64 << 20;
// `REGION_BYTES`: address space reserved once, inaccessible until carved into chunks: every
// page this allocator hands out lies inside it (`owns`). It reserves addresses, not memory; a
// process that needs more than this many chunks serves the rest from the system allocator. A
// host that refuses this much address space (an address-space limit, or an instrumenting
// emulator such as Valgrind) is asked for half as much, down to one chunk.
include!("region_bytes.rs");
const _: () = assert!(REGION_BYTES.is_multiple_of(CHUNK_BYTES));
const _: () = assert!(REGION_BYTES.is_power_of_two() && CHUNK_BYTES.is_power_of_two());
/// Space before a page's first block, a multiple of the granule.
const PAGE_HEADER_BYTES: usize = 64;

/// Block sizes: every granule up to 256 bytes, then four steps per doubling.
pub const CLASS_SIZES: [usize; CLASS_COUNT] = [
    16, 32, 48, 64, 80, 96, 112, 128, 144, 160, 176, 192, 208, 224, 240, 256, 320, 384, 448, 512,
    640, 768, 896, 1024,
];
pub const CLASS_COUNT: usize = 24;
/// The largest size served by granule-step classes.
const GRANULE_CLASSES_MAX_BYTES: usize = 256;

const _: () = assert!(PAGE_HEADER_BYTES >= std::mem::size_of::<Page>());
const _: () = assert!(PAGE_HEADER_BYTES.is_multiple_of(GRANULE_BYTES));
const _: () = assert!(CLASS_SIZES[CLASS_COUNT - 1] == MAX_SMALL_BYTES);
const _: () = assert!(
    CLASS_SIZES[GRANULE_CLASSES_MAX_BYTES / GRANULE_BYTES - 1] == GRANULE_CLASSES_MAX_BYTES
);
const _: () = assert!(CHUNK_BYTES.is_multiple_of(PAGE_BYTES));

/// The granule-scheme size class serving `size` bytes: one class per granule up to
/// `GRANULE_CLASSES_MAX_BYTES`, then four classes per doubling (`CLASS_SIZES`). `None` above
/// `MAX_SMALL_BYTES`. The buddy arenas' power-of-two classes are their own (`buddy`).
pub fn granule_class_of(size: usize) -> Option<usize> {
    if size <= GRANULE_CLASSES_MAX_BYTES {
        return Some(size.max(1).div_ceil(GRANULE_BYTES) - 1);
    }
    if size > MAX_SMALL_BYTES {
        return None;
    }
    let first = GRANULE_CLASSES_MAX_BYTES / GRANULE_BYTES;
    CLASS_SIZES[first..]
        .iter()
        .position(|class_size| size <= *class_size)
        .map(|offset| first + offset)
}

/// A freed block, linked through its first word.
struct FreeBlock {
    next: *mut FreeBlock,
}

/// The header at the start of every page.
#[repr(C)]
struct Page {
    /// Blocks freed back to this page by its owner.
    free: *mut FreeBlock,
    /// Offset of the first never-used block.
    bump: u16,
    /// Blocks handed out and not freed back to the owner (remote frees count until merged).
    used: u16,
    /// Remote frees currently pushing onto `remote_free` or linking onto `owner.remote_pages`.
    remote_inflight: AtomicU32,
    class: u8,
    state: PageState,
    /// Linked into the owner's `remote_pages`, so another remote free need not link it.
    remote_queued: AtomicBool,
    prev: *mut Page,
    next: *mut Page,
    /// The heap whose thread allocates from this page.
    owner: *mut Heap,
    /// Blocks other threads freed, pushed atomically; the owner merges them.
    remote_free: AtomicPtr<FreeBlock>,
    /// The next page in the owner's `remote_pages`.
    remote_next: AtomicPtr<Page>,
}

/// One thread's allocation state.
struct Heap {
    /// The page each class allocates from.
    current: [*mut Page; CLASS_COUNT],
    /// Pages other than `current` that have free blocks, per class.
    partial: [*mut Page; CLASS_COUNT],
    /// Empty pages, any class may take them; linked through `next`.
    empty: *mut Page,
    /// The reserved, never-used remainder of the current chunk.
    chunk_next: usize,
    chunk_end: usize,
    /// Pages of this heap with blocks in `remote_free`, linked through `remote_next`.
    remote_pages: AtomicPtr<Page>,
    /// The next heap in `ABANDONED`.
    next_abandoned: *mut Heap,
    /// Empty pages returned to the kernel (`release_empty_pages`), taken before the chunk's
    /// untouched remainder: the addresses on a stack mapped on first release and faulted in
    /// as it grows, since a returned page's own header, where the empty pool links it, reads
    /// as zero once the kernel takes it.
    decommitted: *mut usize,
    decommitted_len: usize,
    decommitted_cap: usize,
    /// Pages `new_page` handed out since the last release, and in the interval before it: the
    /// pages the next interval is likely to take again, which a release keeps. Two counts, as a
    /// full collection's boundaries release back to back and the second interval takes little.
    taken: usize,
    taken_before: usize,
    /// When this heap last returned pages (`release_empty`), `None` before the first time.
    released_at: Option<Instant>,
}

/// Initial page-address stack capacity mapped on first release; doubles on growth so every
/// quiescent empty page past the working set returns to the kernel.
const INITIAL_DECOMMITTED_CAPACITY: usize = CHUNK_BYTES / PAGE_BYTES / 4;

/// The least time between two returns of one heap's pages: a release sooner than this keeps
/// them, so the intervals it would have closed count as one. mimalloc's purge delay
/// (`purge_delay`, 10 ms by default) and jemalloc's dirty-page decay rest on the same fact:
/// a page emptied by one collection is most often taken again by the next few, and
/// returning it costs a system call plus a zeroing fault on reuse while lowering no peak.
/// Returning at every boundary made 88,374 single-page `madvise` calls in a 0.5 s string
/// concatenation run; paced and coalesced, 984. The scoreboard's string-concat op ran 41%
/// faster (254 -> 150 ns), the other ops and JetStream splay, richards, earley-boyer, raytrace
/// and delta-blue within noise, at the same peak RSS (release build, x86_64 4 vCPU, 2026-11-07).
/// The host's collection-time release of read-only pages measured 10 ms as the pace past which
/// what stays resident is the run's working set.
pub const PURGE_DELAY: Duration = Duration::from_millis(10);

/// A heap and the flag that serializes its use, for heaps no single thread owns.
struct LockedHeap {
    locked: AtomicBool,
    heap: UnsafeCell<Heap>,
}

// SAFETY: the heap is only accessed while `locked` is held.
unsafe impl Sync for LockedHeap {}

impl LockedHeap {
    fn with<R>(&self, f: impl FnOnce(*mut Heap) -> R) -> R {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            std::hint::spin_loop();
        }
        let result = f(self.heap.get());
        self.locked.store(false, Ordering::Release);
        result
    }
}

/// The allocator. One instance serves a process as `#[global_allocator]`; its state lives in
/// per-thread heaps, so every instance shares it.
#[derive(Default)]
pub struct QuenchAlloc;

impl QuenchAlloc {
    pub const fn new() -> Self {
        Self
    }

    /// Serves small requests from now on; until called, every request goes to the system
    /// allocator. Blocks either allocator handed out are freed by it (`owns`).
    pub fn enable() {
        // A dump serves every request from its arena until it ends (`dump`).
        if dump::DUMPING.load(Ordering::Relaxed) {
            return;
        }
        ENABLED.store(true, Ordering::Release);
    }

    fn small_class(layout: Layout) -> Option<usize> {
        if layout.align() > GRANULE_BYTES {
            return None;
        }
        granule_class_of(layout.size())
    }

    /// A block of `layout` from the small classes, else a buddy arena, or null when neither can
    /// serve it. A small layout takes a small class; any other takes the calling thread's
    /// compile arena when it adopted one, else the general arena.
    #[inline(always)]
    unsafe fn allocate_pooled(layout: Layout) -> *mut u8 {
        if let Some(class) = Self::small_class(layout) {
            // SAFETY: a small class.
            let block = unsafe { allocate(class) };
            if !block.is_null() {
                return block;
            }
        }
        if scratch::adopted() {
            let block = scratch::SCRATCH.alloc(layout);
            if !block.is_null() {
                return block;
            }
        }
        large::GENERAL.alloc(layout)
    }

    /// `alloc` once the switch is on: a block from `allocate_pooled`, else a direct mapping.
    #[inline(never)]
    unsafe fn alloc_enabled(layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged.
        let block = unsafe { Self::allocate_pooled(layout) };
        if !block.is_null() {
            return block;
        }
        large::alloc_direct(layout)
    }
}

/// The buddy arena that holds `block`, if one does.
#[inline]
fn arena_owning(block: *mut u8) -> Option<&'static BuddyArena> {
    if scratch::SCRATCH.owns(block) {
        Some(&scratch::SCRATCH)
    } else if large::GENERAL.owns(block) {
        Some(&large::GENERAL)
    } else {
        None
    }
}

#[inline(always)]
fn page_of(block: *mut u8) -> *mut Page {
    (block as usize & !(PAGE_BYTES - 1)) as *mut Page
}

unsafe fn init_page(page: *mut Page, class: usize, owner: *mut Heap) {
    // SAFETY: the caller owns `page`, a writable page.
    unsafe {
        page.write(Page {
            free: ptr::null_mut(),
            bump: PAGE_HEADER_BYTES as u16,
            used: 0,
            remote_inflight: AtomicU32::new(0),
            class: class as u8,
            state: PageState::Full,
            remote_queued: AtomicBool::new(false),
            prev: ptr::null_mut(),
            next: ptr::null_mut(),
            owner,
            remote_free: AtomicPtr::new(ptr::null_mut()),
            remote_next: AtomicPtr::new(ptr::null_mut()),
        });
    }
}

/// Allocates a block of `class` from this thread's heap, or the shared one past its exit.
#[inline(always)]
unsafe fn allocate(class: usize) -> *mut u8 {
    let heap = thread_heap();
    if heap.is_null() {
        // SAFETY: the shared heap is used under its lock.
        return ORPHAN.with(|heap| unsafe { (*heap).allocate(class) });
    }
    // SAFETY: the thread's own heap, used only by this thread.
    unsafe { (*heap).allocate(class) }
}

/// Frees a small block: on the owner's thread directly, else through the page's remote list.
#[inline(always)]
unsafe fn free(block: *mut u8) {
    let page = page_of(block);
    let heap = HEAP.get();
    // SAFETY: the block is allocated from `page`; a heap the thread owns is used only by it.
    unsafe {
        if !heap.is_null() && (*page).owner == heap {
            (*heap).free(page, block);
        } else {
            // Including the shared heap's pages: whoever holds its lock next merges them.
            free_remote(page, block);
        }
    }
}

/// A free block of the page, or null when it is full.
#[inline(always)]
unsafe fn take_block(page: *mut Page, class: usize) -> *mut u8 {
    // SAFETY: the caller passes an initialized page of `class`.
    unsafe {
        let free = (*page).free;
        if !free.is_null() {
            (*page).free = (*free).next;
            (*page).used += 1;
            return free.cast();
        }
        let size = CLASS_SIZES[class];
        let bump = (*page).bump as usize;
        if bump + size > PAGE_BYTES {
            return ptr::null_mut();
        }
        (*page).bump = (bump + size) as u16;
        (*page).used += 1;
        page.cast::<u8>().add(bump)
    }
}

unsafe impl GlobalAlloc for QuenchAlloc {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // The switch first, and the enabled path out of line: until the switch is on, a
        // request costs one load and a jump to the system allocator, with no frame of its own.
        if ENABLED.load(Ordering::Acquire) {
            // SAFETY: forwarded unchanged.
            return unsafe { Self::alloc_enabled(layout) };
        }
        if dump::DUMPING.load(Ordering::Relaxed) {
            return dump::alloc(layout);
        }
        // SAFETY: forwarded unchanged.
        unsafe { System.alloc(layout) }
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Ordering::Acquire) {
            // SAFETY: forwarded unchanged.
            let block = unsafe { Self::allocate_pooled(layout) };
            if block.is_null() {
                // A direct mapping's pages are zero when mapped.
                return large::alloc_direct(layout);
            }
            // SAFETY: the block holds at least `layout.size()` bytes. A reused block is not zero.
            unsafe { block.write_bytes(0, layout.size()) };
            return block;
        }
        if dump::DUMPING.load(Ordering::Relaxed) {
            // The arena's pages are fresh and never reused, so already zero.
            return dump::alloc(layout);
        }
        // The system allocator's zeroed allocation: a large one maps fresh zero pages
        // instead of writing every byte resident.
        // SAFETY: forwarded unchanged.
        unsafe { System.alloc_zeroed(layout) }
    }

    #[inline]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // Until the switch is on, no block is this allocator's.
        if ENABLED.load(Ordering::Acquire) {
            if owns(block) {
                // SAFETY: a block in this allocator's pages came from `alloc`, which took it
                // from its page.
                unsafe { free(block) };
                return;
            }
            if let Some(arena) = arena_owning(block) {
                arena.free(block, layout);
                return;
            }
            if large::free_direct(block) {
                return;
            }
        }
        // A dump's block is never freed (`dump`).
        if owns_dump(block) {
            return;
        }
        // SAFETY: any other block came from the system allocator.
        unsafe { System.dealloc(block, layout) }
    }

    #[inline]
    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let Ok(new_layout) = Layout::from_size_align(new_size, layout.align()) else {
            return ptr::null_mut();
        };
        if ENABLED.load(Ordering::Acquire) {
            if let Some(arena) = arena_owning(block) {
                if arena.realloc_in_place(block, layout, new_size) {
                    return block;
                }
            } else if owns(block)
                && Self::small_class(layout) == Self::small_class(new_layout)
            {
                return block;
            }
        } else if !owns_dump(block) && !dump::DUMPING.load(Ordering::Relaxed) {
            // A system block before the switch stays the system allocator's.
            // SAFETY: the system allocator's block, and it serves every request.
            return unsafe { System.realloc(block, layout, new_size) };
        }
        // SAFETY: a fresh block of the new layout; the old one is valid for its size.
        unsafe {
            let new_block = self.alloc(new_layout);
            if !new_block.is_null() {
                ptr::copy_nonoverlapping(block, new_block, layout.size().min(new_size));
                self.dealloc(block, layout);
            }
            new_block
        }
    }
}

#[cfg(test)]
#[path = "lib/tests.rs"]
mod tests;
