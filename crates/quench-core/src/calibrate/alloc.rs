//! The bytes the process allocates and keeps, counted by `Counting`. The `quench-qc` binary installs
//! it as its global allocator; the library reads the counters, which stay zero elsewhere.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};

static TOTAL: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicI64 = AtomicI64::new(0);

/// A global allocator that delegates to the system allocator and counts what it hands out.
pub struct Counting;

// SAFETY: every method forwards to `System` with the caller's layout and pointer unchanged; only
// the counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size();
        TOTAL.fetch_add(size as u64, Relaxed);
        LIVE.fetch_add(size as i64, Relaxed);
        // SAFETY: forwarded unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as i64, Relaxed);
        // SAFETY: `ptr` came from `System` with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let grown = new_size as i64 - layout.size() as i64;
        if grown > 0 {
            TOTAL.fetch_add(grown as u64, Relaxed);
        }
        LIVE.fetch_add(grown, Relaxed);
        // SAFETY: forwarded unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// The bytes allocated so far, and the bytes allocated and not yet freed.
#[must_use]
pub fn totals() -> (u64, u64) {
    (TOTAL.load(Relaxed), LIVE.load(Relaxed).max(0) as u64)
}
