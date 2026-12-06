//! A live census of the heap's actual record spaces and owned payloads.
//! Shared array/string storage is charged once; collecting a census adds no
//! allocation-path instrumentation and does not execute guest code.
use super::{Cell, CellKind, CollectionRecord, CollectionStorage, Heap};
use crate::value::Value;
use std::mem::size_of;

#[path = "memory_stats/direct_flags.rs"]
mod direct_flags;
#[path = "memory_stats/live_census.rs"]
mod live_census;
use direct_flags::DirectFlags;
use live_census::LiveCensus;

/// Allocated heap records, arenas and unique backing storage at one instant.
pub struct HeapMemoryComposition {
    pub cell_counts: [usize; CellKind::COUNT],
    pub cell_variant_names: Vec<&'static str>,
    pub cell_variant_counts: Vec<usize>,
    pub slot_arena_reserved_bytes: usize,
    pub object_record_reserved_bytes: usize,
    pub object_record_reusable_ids: usize,
    pub object_record_allocation_scan_cursor: usize,
    pub array_record_reserved_bytes: usize,
    pub array_record_reusable_ids: usize,
    pub array_record_allocation_scan_cursor: usize,
    pub function_record_reserved_bytes: usize,
    pub promise_record_reserved_bytes: usize,
    pub await_record_reserved_bytes: usize,
    pub iterator_record_reserved_bytes: usize,
    pub collection_record_reserved_bytes: usize,
    pub string_record_reserved_bytes: usize,
    pub v128_record_reserved_bytes: usize,
    pub v128_record_used_bytes: usize,
    pub legacy_cell_record_reserved_bytes: usize,
    pub free_slot_metadata_bytes: usize,
    pub slot_size_bytes: usize,
    pub cell_size_bytes: usize,
    pub object_header_size_bytes: usize,
    pub occupied_slots: usize,
    /// Live values held in object or array records rather than the slot arena.
    pub direct_records: usize,
    pub object_headers: usize,
    pub embedded_object_headers: usize,
    pub boxed_object_headers: usize,
    pub boxed_object_header_bytes: usize,
    pub object_property_counts_by_width: Vec<usize>,
    pub inline_property_attribution_bytes: usize,
    pub property_arena_used_values: usize,
    pub property_arena_capacity_values: usize,
    pub live_property_used_values: usize,
    pub live_property_capacity_values: usize,
    pub live_property_used_values_by_width: Vec<usize>,
    pub live_property_capacity_values_by_width: Vec<usize>,
    pub property_arena_values_bytes: usize,
    pub property_arena_metadata_bytes: usize,
    pub dense_array_elements_bytes: usize,
    pub dense_array_headers_bytes: usize,
    pub dense_array_backing_count: usize,
    pub sparse_array_sidecar_bytes: usize,
    pub string_buffers_bytes: usize,
    pub string_buffer_count: usize,
    /// Byte lengths of the unique ArrayBuffer backing stores: memory outside the heap
    /// proper, as V8 counts it (`external`, `arrayBuffers`).
    pub array_buffer_bytes: usize,
    /// The heap allocations those backing stores own.
    pub array_buffer_store_bytes: usize,
    pub cell_payload_bytes: usize,
    pub other_cell_payload_bytes: usize,
    /// Diagnostic backing census, overlapping the existing environment payload estimate.
    pub environment_logical_slots: usize,
    pub environment_storage_bytes: usize,
    pub environment_sparse_count: usize,
    pub profile_instrumentation_bytes: usize,
}

impl Heap {
    #[cfg(feature = "profile-memory")]
    pub(crate) fn report_record_pages(&self, phase: &str) {
        self.object_records.report_pages("object", phase);
        self.array_records.report_pages("array", phase);
        self.function_records.report_pages("function", phase);
        self.string_records.report_pages("string", phase);
    }

    /// The `CellKind` a live value's cell counts as in `memory_composition`.
    fn live_cell_kind(&self, identity: Value, cell: Option<&Cell>) -> usize {
        let flags = DirectFlags::of(identity);
        if let Some(kind) = flags.early_cell_kind() {
            return kind;
        }
        if flags.collection {
            self.collection(identity)
                .map_or(CellKind::Map, CollectionRecord::cell_kind) as usize
        } else if flags.await_state {
            CellKind::AwaitState as usize
        } else if flags.object || flags.promise {
            CellKind::Object as usize
        } else if flags.array {
            CellKind::Array as usize
        } else if flags.function {
            CellKind::Function as usize
        } else {
            Self::cell_kind(cell.expect("live legacy value has a Cell")) as usize
        }
    }

    /// The variant name a live value's cell is profiled under in `memory_composition`.
    fn live_cell_variant_name(&self, identity: Value, cell: Option<&Cell>) -> &'static str {
        let flags = DirectFlags::of(identity);
        if let Some(name) = flags.early_variant_name() {
            return name;
        }
        if let Some(name) = flags.async_variant_name() {
            return name;
        }
        if flags.collection {
            match self
                .collection(identity)
                .map(|collection| &collection.entries)
            {
                Some(CollectionStorage::Set(_)) => "set",
                _ => "map",
            }
        } else if flags.string {
            "string"
        } else {
            cell.expect("live legacy value has a Cell")
                .profile_variant_name()
        }
    }

    pub(crate) fn memory_composition(&self) -> HeapMemoryComposition {
        let mut census = LiveCensus::new();
        self.for_each_live_value(|identity| census.count_value(self, identity));
        census.finish(self)
    }
}

impl HeapMemoryComposition {
    /// Bytes the heap holds for live values: their slots, object headers, used property
    /// values and payloads. ArrayBuffer backing stores are external memory, outside it.
    pub fn used_bytes(&self) -> usize {
        (self.occupied_slots - self.direct_records) * self.slot_size_bytes
            + self.embedded_object_headers * self.object_header_size_bytes
            + self.boxed_object_header_bytes
            + self.live_property_used_values * size_of::<crate::Value>()
            + self.cell_payload_bytes
            + self.v128_record_used_bytes
            + self.sparse_array_sidecar_bytes
    }

    /// Bytes the heap has reserved: arenas and records at capacity, plus payloads; like
    /// `used_bytes`, without ArrayBuffer backing stores.
    pub fn reserved_bytes(&self) -> usize {
        self.slot_arena_reserved_bytes
            + self.object_record_reserved_bytes
            + self.array_record_reserved_bytes
            + self.function_record_reserved_bytes
            + self.promise_record_reserved_bytes
            + self.await_record_reserved_bytes
            + self.iterator_record_reserved_bytes
            + self.collection_record_reserved_bytes
            + self.string_record_reserved_bytes
            + self.v128_record_reserved_bytes
            + self.legacy_cell_record_reserved_bytes
            + self.free_slot_metadata_bytes
            + self.boxed_object_header_bytes
            + self.property_arena_values_bytes
            + self.property_arena_metadata_bytes
            + self.cell_payload_bytes
            + self.sparse_array_sidecar_bytes
    }
}
