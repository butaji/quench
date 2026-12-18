//! The dump arena: while a process dumps (`begin_dump`), every allocation bumps through one
//! range at a fixed address, so the memory its state reaches lies in that range and in the
//! fixed reservations (`fixed_space`), and a later run of the same binary can map it back at
//! the same addresses. A block in the range is never freed: a free of one is
//! dropped and a reallocation copies it out, so the arena needs no allocator state of its own
//! and the dumped heaps need not be adopted. What the run frees of the dump stays mapped,
//! bounded by the dump's size; a page of it the run never touches is never resident.

use super::span::{self, Span};
use std::alloc::Layout;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// The arena's address: below the fixed reservations (`fixed_space`), above a no-PIE
/// executable and its heap.
pub const DUMP_BASE: usize = 0x0f00_0000_0000;
/// The arena's reservation; only what a dump uses is ever touched.
const DUMP_BYTES: usize = 1 << 34;
/// The arena's range.
const DUMP: Span = Span::new(DUMP_BASE, DUMP_BYTES);
/// The reserved tail of the arena: the library image is mapped here while dumping (`dump_image`),
/// so a dump's span ends below it and a snapshot does not store the image.
pub const IMAGE_AT: usize = DUMP_BASE + DUMP_BYTES - IMAGE_RESERVE;
/// The size of the image's window: the largest library image a dump maps.
const IMAGE_RESERVE: usize = 1 << 30;

/// The smallest alignment of an arena block.
const MIN_BLOCK_ALIGN: usize = 16;

/// The next free byte while dumping; `DUMP_BASE` before.
static TOP: AtomicUsize = AtomicUsize::new(DUMP_BASE);
/// Whether allocations bump through the arena.
pub(crate) static DUMPING: AtomicBool = AtomicBool::new(false);

/// Whether `block` lies in the arena: a constant range compare.
#[inline(always)]
pub fn owns_dump(block: *const u8) -> bool {
    DUMP.contains(block)
}

/// Starts serving every allocation from the arena, reserving it; false where its range cannot
/// be had. Call before the state to dump is made, on a process that has not enabled the
/// small-object allocator (`QuenchAlloc::enable`), whose blocks a dump could not hold.
pub fn begin_dump() -> bool {
    if !cfg!(target_os = "linux") || super::ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    // SAFETY: the arena's range, mapped only where nothing is mapped.
    if !unsafe {
        span::fixed(
            DUMP_BASE,
            DUMP_BYTES,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_NORESERVE,
        )
    } {
        return false;
    }
    TOP.store(DUMP_BASE, Ordering::Relaxed);
    DUMPING.store(true, Ordering::Release);
    true
}

/// Stops dumping; the arena's used span, from `DUMP_BASE`.
pub fn end_dump() -> (usize, usize) {
    DUMPING.store(false, Ordering::Release);
    (DUMP_BASE, TOP.load(Ordering::Relaxed) - DUMP_BASE)
}

/// Starts the arena's next allocation on a fresh page while dumping: a phase of the dumped
/// run (a section of a restored snapshot) then starts on the same page offset in every
/// dump of the binary, whatever the phases before it allocated, so its pages are the same
/// bytes in two dumps whose earlier phases differ and are stored once.
pub fn align_dump_phase() {
    if DUMPING.load(Ordering::Relaxed) {
        // An empty block: the cursor moves to the boundary and no further.
        let _ = span::bump(&TOP, PHASE_ALIGN, 0, IMAGE_AT);
    }
}

/// A phase's alignment in the arena (`align_dump_phase`).
const PHASE_ALIGN: usize = 4096;

/// A block of the arena for `layout`, or null once it is spent.
pub(crate) fn alloc(layout: Layout) -> *mut u8 {
    let align = layout.align().max(MIN_BLOCK_ALIGN);
    span::bump(&TOP, align, layout.size().max(1), IMAGE_AT)
        .map_or(std::ptr::null_mut(), |start| start as *mut u8)
}

/// The address of a library image of `len` bytes while dumping: its window at `IMAGE_AT`, which
/// the caller maps over the reservation; `None` when not dumping or the image is too large.
pub fn dump_image(len: usize) -> Option<usize> {
    (DUMPING.load(Ordering::Acquire) && len <= IMAGE_RESERVE).then_some(IMAGE_AT)
}
