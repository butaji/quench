//! Zero pages: the allocator's large zeroed requests, taken from the kernel, not from a fill.
//!
//! A buffer a program allocates and never writes must cost nothing of it, so a zeroed request
//! of `LARGE_MIN_BYTES` or more is served from anonymous pages the kernel zeroes on first
//! touch. The system allocator's `calloc` promises that only for pages it maps fresh: a block
//! it recycles it zeroes by writing every byte, so an earlier large allocation of the program
//! decides whether the next ArrayBuffer costs a 64 MiB memset (measured: a one-byte typed
//! array's first buffer committed 64 MiB on Darwin, the allocator's recycled metadata).
//!
//! One region, reserved once and inaccessible until carved into spans, holds every such buffer
//! (`owns` is one address-range compare, as for the small pages). A span is a power-of-two
//! number of pages, the class above the request. A freed span is mapped inaccessible again, so
//! its pages leave at once and its address stays this module's; a request of its class maps it
//! fresh, zero from the kernel, and faults in only what it touches. The region's remainder is
//! taken by `ZERO_NEXT` alone: a span is never shared, so two threads take two spans without a
//! lock. A span no free list has room for keeps its address and loses its pages; the region's
//! remainder moves past it. A request no class or no remaining span serves stays the system
//! allocator's.

use std::alloc::Layout;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::large::LARGE_MIN_BYTES;

/// The span's unit: the least large block, so a span is a power of two of them and of every
/// host page, and a span of its own size is page-aligned wherever it starts.
const UNIT_BYTES: usize = LARGE_MIN_BYTES;
/// Address space reserved once: spans of up to a class of it, faulted page by page.
const ZERO_REGION_BYTES: usize = 1 << 36;
/// The smallest region a host that refuses that much address space is asked for.
const ZERO_REGION_MIN_BYTES: usize = 1 << 30;
/// log2 of the largest class in units: the whole region, so one buffer may take it all.
const MAX_CLASS: usize = ZERO_REGION_BYTES.trailing_zeros() as usize - UNIT_BYTES.trailing_zeros() as usize;
const CLASSES: usize = MAX_CLASS + 1;
/// Freed spans the region remembers, by class: what a recurring buffer of a class reuses.
const CACHED: usize = 32;

const _: () = assert!(ZERO_REGION_BYTES.is_power_of_two() && ZERO_REGION_MIN_BYTES.is_power_of_two());
const _: () = assert!(ZERO_REGION_MIN_BYTES >= 2 * UNIT_BYTES);

/// The span of `class`: `UNIT_BYTES << class`, a power of two, so a span starts on its own size.
const fn span_bytes(class: usize) -> usize {
    UNIT_BYTES << class
}

/// The class of a request: the fewest units holding `layout`, rounded up to a power of two.
/// `None` below `LARGE_MIN_BYTES` (the small classes' and the arena's), above the largest span,
/// or for an alignment no span start serves.
fn class_of(layout: Layout) -> Option<usize> {
    if layout.size() < LARGE_MIN_BYTES || layout.align() > UNIT_BYTES {
        return None;
    }
    let units = layout.size().div_ceil(UNIT_BYTES).checked_next_power_of_two()?;
    let class = units.trailing_zeros() as usize;
    (class <= MAX_CLASS).then_some(class)
}

/// The region's first address and length, or zero before it is made or after it failed.
static BASE: AtomicUsize = AtomicUsize::new(0);
static LEN: AtomicUsize = AtomicUsize::new(0);
/// The one attempt at the reservation: a refusal is not retried for every buffer.
static RESERVED: std::sync::Once = std::sync::Once::new();
/// The offset in the region of the next span no free list holds.
static ZERO_NEXT: AtomicUsize = AtomicUsize::new(0);

/// A freed span's offset and class; `class` is `CLASSES` in an empty entry.
#[derive(Clone, Copy)]
struct Freed {
    offset: usize,
    class: usize,
}

impl Freed {
    const EMPTY: Self = Self { offset: 0, class: CLASSES };
}

/// The freed spans, newest last: a stack per class, in one array.
static FREED: Mutex<[Freed; CACHED]> = Mutex::new([Freed::EMPTY; CACHED]);

/// Reserves the region, halving the request until the host grants it.
fn reserve_region() {
    let mut length = ZERO_REGION_BYTES;
    loop {
        // SAFETY: a fresh inaccessible anonymous reservation; nothing else uses its addresses.
        let reserved = unsafe {
            libc::mmap(
                ptr::null_mut(),
                length,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                -1,
                0,
            )
        };
        if reserved != libc::MAP_FAILED {
            LEN.store(length, Ordering::Relaxed);
            BASE.store(reserved as usize, Ordering::Release);
            return;
        }
        if length == ZERO_REGION_MIN_BYTES {
            return;
        }
        length >>= 1;
    }
}

/// The region's base, reserving it on first use; zero if it failed.
#[cold]
fn region_base() -> usize {
    // `Once` waits on a futex and never allocates, so the allocator may use it.
    RESERVED.call_once(reserve_region);
    BASE.load(Ordering::Acquire)
}

/// Whether `block` lies in the region's spans.
#[inline(always)]
pub(crate) fn owns(block: *const u8) -> bool {
    let base = BASE.load(Ordering::Relaxed);
    base != 0 && (block as usize).wrapping_sub(base) < LEN.load(Ordering::Relaxed)
}

/// The zeroed span serving `layout`, or null where the region cannot: a host that refused it,
/// a class past the largest span, or every span of the region taken.
///
/// # Safety
/// As `GlobalAlloc::alloc_zeroed`.
pub(crate) unsafe fn alloc(layout: Layout) -> *mut u8 {
    let Some(class) = class_of(layout) else {
        return ptr::null_mut();
    };
    let base = region_base();
    if base == 0 {
        return ptr::null_mut();
    }
    let Some(offset) = take(class).or_else(|| bump(class)) else {
        return ptr::null_mut();
    };
    // The span's own pages, zero until the program writes them.
    map_span(base, offset, span_bytes(class), libc::PROT_READ | libc::PROT_WRITE)
        .then(|| (base + offset) as *mut u8)
        .unwrap_or(ptr::null_mut())
}

/// Returns `block`, a span this module made for `layout`, to the region's free list, its pages
/// gone and its address kept for a later request of its class.
///
/// # Safety
/// `block` is a live span of `alloc` with `layout`, and its bytes are no longer read.
pub(crate) unsafe fn free(block: *mut u8, layout: Layout) {
    let Some(class) = class_of(layout) else {
        return;
    };
    let base = BASE.load(Ordering::Relaxed);
    let offset = block as usize - base;
    // An inaccessible mapping of the same range: the pages leave at once, and no other mapping
    // of the process can take the address while the free list holds it. Where the host refuses
    // that mapping the span still goes back: the next request of its class maps it fresh.
    let _ = map_span(base, offset, span_bytes(class), libc::PROT_NONE);
    let mut freed = FREED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(entry) = freed.iter_mut().find(|entry| entry.class == CLASSES) {
        *entry = Freed { offset, class };
    }
}

/// Maps `bytes` at `base + offset` in place, zeroed by the kernel, `protection` wide; `false`
/// where the host refuses it.
fn map_span(base: usize, offset: usize, bytes: usize, protection: libc::c_int) -> bool {
    let address = (base + offset) as *mut libc::c_void;
    // SAFETY: the range lies in this module's reservation, which no other mapping holds.
    let mapped = unsafe {
        libc::mmap(
            address,
            bytes,
            protection,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | libc::MAP_FIXED,
            -1,
            0,
        )
    };
    mapped == address
}

/// The free span of `class`, taken; `None` where the class's spans are all in use.
fn take(class: usize) -> Option<usize> {
    let mut freed = FREED.lock().unwrap_or_else(PoisonError::into_inner);
    let entry = freed.iter_mut().find(|entry| entry.class == class)?;
    let offset = entry.offset;
    *entry = Freed::EMPTY;
    Some(offset)
}

/// A span of `class` from the region's untouched remainder, its address taken.
fn bump(class: usize) -> Option<usize> {
    let bytes = span_bytes(class);
    let length = LEN.load(Ordering::Relaxed);
    loop {
        let next = ZERO_NEXT.load(Ordering::Relaxed);
        // A span starts on its own size, so a smaller class's span never straddles two.
        let start = next.next_multiple_of(bytes);
        if start.checked_add(bytes)? > length {
            return None;
        }
        if ZERO_NEXT.compare_exchange_weak(next, start + bytes, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            return Some(start);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(bytes: usize) -> Layout {
        Layout::from_size_align(bytes, 1).unwrap()
    }

    fn bytes(block: *mut u8, layout: Layout) -> Vec<u8> {
        // SAFETY: the caller passes a live span of `layout`.
        unsafe { std::slice::from_raw_parts(block, layout.size()) }.to_vec()
    }

    #[test]
    fn a_large_zeroed_request_is_zero_pages_of_the_region() {
        let layout = layout(2 << 20);
        // SAFETY: an allocation of this module.
        let block = unsafe { alloc(layout) };
        assert!(!block.is_null() && owns(block));
        assert!(bytes(block, layout).iter().all(|byte| *byte == 0));
        assert_eq!(block as usize % span_bytes(class_of(layout).unwrap()), 0);
        // SAFETY: the span, its contents read.
        unsafe { free(block, layout) };
    }

    #[test]
    fn a_freed_span_comes_back_zeroed_for_the_next_request_of_its_class() {
        let layout = layout(4 << 20);
        // SAFETY: allocations and frees of this module.
        unsafe {
            let first = alloc(layout);
            assert!(!first.is_null());
            first.write_bytes(0xab, layout.size());
            free(first, layout);
            let second = alloc(layout);
            assert_eq!(second, first, "the class's freed span is taken before the region's");
            assert!(bytes(second, layout).iter().all(|byte| *byte == 0));
            free(second, layout);
        }
    }

    #[test]
    fn requests_a_span_cannot_serve_are_not_this_module_s() {
        assert_eq!(class_of(layout(LARGE_MIN_BYTES - 1)), None);
        assert_eq!(class_of(layout(span_bytes(MAX_CLASS) + 1)), None);
        assert_eq!(class_of(Layout::from_size_align(LARGE_MIN_BYTES, 2 * UNIT_BYTES).unwrap()), None);
        assert_eq!(class_of(Layout::from_size_align(LARGE_MIN_BYTES, UNIT_BYTES).unwrap()), Some(0));
        assert_eq!(class_of(layout(LARGE_MIN_BYTES)), Some(0), "one unit is one span");
        assert_eq!(class_of(layout(3 << 20)), Some(2), "three units round up to four");
        assert_eq!(span_bytes(MAX_CLASS), ZERO_REGION_BYTES);
    }
}
