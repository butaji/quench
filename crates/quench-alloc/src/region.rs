use super::span::{self, Span};
use super::*;

/// The reservation's first address, or zero before it is made (or after it failed).
pub(crate) static REGION_BASE: AtomicUsize = AtomicUsize::new(0);
/// The reservation's length, stored before its base is published; zero before it is made.
pub(crate) static REGION_LEN: AtomicUsize = AtomicUsize::new(0);
/// The one attempt at the reservation, so a failure is not retried on every page. Threads
/// that ask while it runs wait for it: one that read "attempted" before the base was stored
/// had taken no chunk and served its request from the system allocator (seen as a parallel
/// test's heap reserving a page its own frees should have covered).
pub(crate) static REGION_RESERVED: std::sync::Once = std::sync::Once::new();
/// The offset in the reservation of the next chunk any heap takes.
pub(crate) static REGION_NEXT: AtomicUsize = AtomicUsize::new(0);
/// Whether small requests are served here (`QuenchAlloc::enable`); before, every request
/// goes to the system allocator.
pub(crate) static ENABLED: AtomicBool = AtomicBool::new(false);

/// The reservation's base, reserving it on first use; zero if it failed.
#[cold]
pub(crate) fn region_base() -> usize {
    // `Once` waits on a futex and never allocates, so the allocator may use it.
    REGION_RESERVED.call_once(reserve_region);
    REGION_BASE.load(Ordering::Acquire)
}

/// Reserves the region, halving the request down to one chunk until the kernel grants it.
pub(crate) fn reserve_region() {
    let mut length = REGION_BYTES;
    loop {
        // SAFETY: a fresh inaccessible anonymous reservation; nothing else uses its addresses.
        let reserved = unsafe { map_anonymous(length, libc::PROT_NONE, libc::MAP_NORESERVE) };
        if reserved != libc::MAP_FAILED {
            REGION_LEN.store(length, Ordering::Relaxed);
            REGION_BASE.store(reserved as usize, Ordering::Release);
            return;
        }
        if length == CHUNK_BYTES {
            return;
        }
        length >>= 1;
    }
}

/// A fresh chunk of the reservation, made writable, or `None` once it is spent.
#[cold]
pub(crate) fn take_chunk() -> Option<usize> {
    let base = region_base();
    if base == 0 {
        return None;
    }
    let len = REGION_LEN.load(Ordering::Relaxed);
    let offset = span::bump(&REGION_NEXT, CHUNK_BYTES, CHUNK_BYTES, len)?;
    let chunk = base + offset;
    // SAFETY: a chunk of the reservation no heap has taken; pages fault in on first touch.
    let protected = unsafe {
        libc::mprotect(
            chunk as *mut libc::c_void,
            CHUNK_BYTES,
            libc::PROT_READ | libc::PROT_WRITE,
        )
    };
    (protected == 0).then_some(chunk)
}

/// Returns the calling thread's empty pages, and the general arena's free pages, to the kernel,
/// as a host does after a collection has emptied them. The thread's pages are released past as
/// many as either of its last two intervals between releases took: a steady cycle's pages stay
/// resident for the next, and what a burst left beyond them goes. Returned pages come back
/// zeroed when next used, before any untouched page of the chunk.
pub fn release_empty_pages() {
    large::GENERAL.release();
    let heap = thread_heap();
    if !heap.is_null() {
        // SAFETY: the calling thread owns its heap.
        unsafe { (*heap).release_empty(Instant::now()) };
    }
}

/// Returns every empty pool page and general-arena free page to the kernel immediately, without
/// retaining prior burst pages or waiting for `PURGE_DELAY`.
pub fn release_all_empty_pages() {
    large::GENERAL.release();
    let heap = thread_heap();
    if !heap.is_null() {
        // SAFETY: the calling thread owns its heap.
        unsafe { (*heap).release_all_empty(Instant::now()) };
    }
}

/// Whether `block` lies in this allocator's pages.
#[inline(always)]
pub fn owns(block: *const u8) -> bool {
    // A block of the reservation reached this thread after its length was stored.
    let base = REGION_BASE.load(Ordering::Acquire);
    base != 0 && Span::new(base, REGION_LEN.load(Ordering::Relaxed)).contains(block)
}
