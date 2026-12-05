//! The heap's sizing constants: the dense hole budget, the parallel mark and sweep sizes, the trim thresholds and the unit-string tables.

use super::*;

// Keep implicit holes in dense storage when their one-time allocation is
// bounded. 1 MiB covers the measured 16,900-slot NavierStokes grids and the
// 131,072-bucket tables hash-map's rehash allocates with `new Array(capacity)`,
// which at its load factor never fill enough to turn dense, while still sending
// genuinely large `new Array(length)` allocations to the sparse representation.
// The slot limit is derived from Value's representation.
pub(super) const DENSE_ARRAY_HOLE_BUDGET_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_DENSE_ARRAY_HOLE_LENGTH: usize =
    DENSE_ARRAY_HOLE_BUDGET_BYTES / size_of::<Value>();
// A sparse element is an index and a value in a hash table, at least this many dense slots;
// a sparse array whose elements fill as many slots as its length turns dense.
pub(super) const SPARSE_ENTRY_SLOTS: usize = size_of::<(usize, Value)>() / size_of::<Value>();

/// Whether `present` elements of an array of `length` fill as many dense slots as its
/// length, so dense storage takes no more words than sparse entries would.
pub(super) fn dense_storage_fits(present: usize, length: usize) -> bool {
    present.saturating_mul(SPARSE_ENTRY_SLOTS) >= length
}
#[quench_macros::test_visible]
pub(crate) use pacing::PromotionAge;
pub use pacing::{MemoryPolicy, memory_mix_has};
/// The prototypes `Heap::mark_prototype` remembers: an ordinary object's and an array's,
/// whose allocations alternate (array literals and objects in one request handler), so one
/// remembered prototype would look the other up on nearly every allocation.
pub(super) const MARKED_PROTOTYPE_WAYS: usize = 2;
#[inline(always)]
pub(super) fn payload_unit() -> usize {
    PAYLOAD_BYTES_PER_ALLOCATION
}
/// The fewest allocations after which a collection is full on a small heap: the first
/// collection runs after the young minimum, and is full once the allocation cap has passed.
#[quench_macros::test_visible]
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn full_collection_allocation_bound(policy: MemoryPolicy) -> usize {
    let pacing = policy.pacing();
    pacing.minimum_young.max(pacing.minimum_allocation_cap)
}
/// Payload bytes beside a cell (string units, array elements) that weigh as one more
/// allocation toward the next collection.
pub(super) const PAYLOAD_BYTES_PER_ALLOCATION: usize = 64;
/// The fewest cells for which a collection runs on the parallel pool: live slots and live
/// records for a mark (`Heap::parallel_mark`), which visits what is live, and allocated slots
/// for a sweep (`sweep_full_parallel`), which visits every slot. Below it a full mark takes a
/// few milliseconds, which rounds do not shorten: on a synthetic Throughput record graph
/// (4-vCPU Linux x86_64, four markers) the explicit full collections took as long as serial
/// ones at 52K and 110K live cells, 27% less at 223K and 52% less mark at 1.65M. A
/// MemoryFirst heap rarely reaches it.
pub(super) const PARALLEL_MARK_MINIMUM_CELLS: usize = 50_000;
pub(super) const PARALLEL_MARK_MAX_THREADS: usize = 4;
/// The deepest a marker's stack grows before it offers half to an idle worker. A pointer-deep
/// graph keeps its stack shallow (V8-v7 Splay's tree and payload trees), so at 256 helpers
/// starved: Splay's full mark took 345 ms on one marker and 245 ms on four, 140 ms at 16
/// (4-vCPU Linux x86_64, `profile-gc-time` experiment build, five runs each; 32 gave 147 ms,
/// 8 gave 139-179 ms).
pub(super) const PARALLEL_MARK_SPLIT_THRESHOLD: usize = 16;
pub(super) const PARALLEL_MARK_STACK_SIZE_BYTES: usize = 256 * 1024;
pub(super) const PARALLEL_SWEEP_SLAB_BATCH_SIZE: usize = 8;


/// The ASCII code units, one past the last (`Heap::ascii_unit_strings`).
pub(crate) const ASCII_UNITS: usize = 0x80;
/// The Latin-1 code units, one past the last: `Heap::ascii_unit_strings` holds a string for
/// each, the ASCII ones first (the table's readers index it by ASCII unit), then the rest
/// that a byte decode (`String.fromCharCode(byte)`) makes.
pub(crate) const UNIT_STRINGS: usize = 0x100;

/// Dead prototype record ids a heap withholds from reuse (`Heap::retire_dead_prototypes`)
/// before it advances `prototype_layout_epoch` and retires its chain cells once and frees them
/// all. A withheld id costs one record's space; each advance retires every cache and proof the
/// VM holds.
pub(super) const WITHHELD_PROTOTYPE_IDS: usize = 4096;
/// A full collection that frees more payload than this returns the allocator's free memory to
/// the kernel (`release_freed_allocator_memory`).
pub(super) const FREED_TRIM_BYTES: usize = 16 << 20;
/// A full collection that frees more than a quarter of the payload it swept returns it too, once
/// it frees at least this much: a small heap's share is not worth a trim.
pub(super) const FREED_TRIM_SHARE_MIN_BYTES: usize = 1 << 20;
/// The share of the payload a full collection must free, as `1 / FREED_TRIM_SHARE_FRACTION`.
pub(super) const FREED_TRIM_SHARE_FRACTION: usize = 4;

