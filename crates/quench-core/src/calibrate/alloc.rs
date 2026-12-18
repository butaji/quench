//! The bytes the process allocates and keeps, counted by `Counting`. The `quench-qc` binary installs
//! it as its global allocator; the library reads the counters, which stay zero elsewhere.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering::Relaxed};

/// Counters per thread: one shared pair would be a cache line every allocation of every thread
/// fights over. A thread takes its shard once, and `totals` sums the shards.
const SHARDS: usize = 16;

#[repr(align(64))]
struct Shard {
    total: AtomicU64,
    live: AtomicI64,
}

static SHARD_TABLE: [Shard; SHARDS] = [const {
    Shard {
        total: AtomicU64::new(0),
        live: AtomicI64::new(0),
    }
}; SHARDS];
static NEXT_SHARD: AtomicUsize = AtomicUsize::new(0);
const NO_SHARD: usize = usize::MAX;

thread_local! {
    static SHARD_OF_THREAD: Cell<usize> = const { Cell::new(NO_SHARD) };
}

/// This thread's counters (no allocation: the allocator calls this).
fn shard() -> &'static Shard {
    let index = SHARD_OF_THREAD.with(|s| {
        if s.get() == NO_SHARD {
            s.set(NEXT_SHARD.fetch_add(1, Relaxed) % SHARDS);
        }
        s.get()
    });
    &SHARD_TABLE[index]
}

/// A global allocator that delegates to the system allocator and counts what it hands out.
pub struct Counting;

// SAFETY: every method forwards to `System` with the caller's layout and pointer unchanged; only
// the counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size();
        let shard = shard();
        shard.total.fetch_add(size as u64, Relaxed);
        shard.live.fetch_add(size as i64, Relaxed);
        // SAFETY: forwarded unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        shard().live.fetch_sub(layout.size() as i64, Relaxed);
        // SAFETY: `ptr` came from `System` with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let grown = new_size as i64 - layout.size() as i64;
        let shard = shard();
        if grown > 0 {
            shard.total.fetch_add(grown as u64, Relaxed);
        }
        shard.live.fetch_add(grown, Relaxed);
        // SAFETY: forwarded unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// The bytes allocated so far, and the bytes allocated and not yet freed.
#[must_use]
pub fn totals() -> (u64, u64) {
    let total = SHARD_TABLE.iter().map(|s| s.total.load(Relaxed)).sum();
    let live: i64 = SHARD_TABLE.iter().map(|s| s.live.load(Relaxed)).sum();
    (total, live.max(0) as u64)
}
