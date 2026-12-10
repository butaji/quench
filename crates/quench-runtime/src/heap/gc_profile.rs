//! The GC profile counters a heap keeps when profiling is compiled in.

use super::*;

#[cfg(feature = "profile-aggregate")]
#[derive(Clone, Copy)]
pub(crate) struct GcAggregate {
    pub allocated_kinds: [u64; CellKind::COUNT],
    pub allocated_payload_bytes: [u64; CellKind::COUNT],
    pub allocated_size_buckets: [[u64; crate::profile::SIZE_BUCKETS]; CellKind::COUNT],
    pub roots: u64,
    pub work_items: u64,
    pub max_worklist: u64,
    pub marked: u64,
    pub freed: u64,
    pub sweep_slots: u64,
    pub remembered_owner_scans: u64,
    pub young_cells_swept: u64,
    pub allocations_between_collections_total: u64,
    pub allocations_between_collections_min: u64,
    pub allocations_between_collections_max: u64,
    pub survivors_total: u64,
    pub survivors_min: u64,
    pub survivors_max: u64,
    pub marked_kinds: [u64; CellKind::COUNT],
}

#[cfg(feature = "profile-aggregate")]
impl Default for GcAggregate {
    fn default() -> Self {
        Self {
            allocated_kinds: [0; CellKind::COUNT],
            allocated_payload_bytes: [0; CellKind::COUNT],
            allocated_size_buckets: [[0; crate::profile::SIZE_BUCKETS]; CellKind::COUNT],
            roots: 0,
            work_items: 0,
            max_worklist: 0,
            marked: 0,
            freed: 0,
            sweep_slots: 0,
            remembered_owner_scans: 0,
            young_cells_swept: 0,
            allocations_between_collections_total: 0,
            allocations_between_collections_min: u64::MAX,
            allocations_between_collections_max: 0,
            survivors_total: 0,
            survivors_min: u64::MAX,
            survivors_max: 0,
            marked_kinds: [0; CellKind::COUNT],
        }
    }
}

#[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
#[derive(Clone, Copy)]
pub(crate) struct GcProfile {
    #[cfg(feature = "profile-aggregate")]
    pub aggregate: GcAggregate,
    pub mark_nanos: u64,
    pub full_mark_nanos: u64,
    pub minor_mark_nanos: u64,
    pub sweep_nanos: u64,
    /// The sweep's phases: slot cells, direct records, and property-arena compaction.
    pub sweep_phase_nanos: [u64; 3],
    pub mark_clear_nanos: u64,
    /// VM-side collection phases: owner edges, root gathering, shape-trace setup, and
    /// the work after the heap collection.
    pub vm_phase_nanos: [u64; 4],
    pub full_collections: u64,
    pub minor_collections: u64,
}
