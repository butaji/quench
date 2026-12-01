//! A live census of the heap's actual record spaces and owned payloads.
//! Shared array/string storage is charged once; collecting a census adds no
//! allocation-path instrumentation and does not execute guest code.
use super::{
    Cell, CellKind, CollectionRecord, CollectionStorage, FreeSlotBitmap, Heap, Object, Slot,
    WasmGcRecord,
};
use crate::value::Value;
use crate::value_vec::INLINE_PROPERTY_COUNT;
use std::collections::{BTreeMap, HashSet};
use std::mem::size_of;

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

/// Which direct-record family a live value's identity names (`Value::direct_*_index`).
struct DirectFlags {
    array: bool,
    object: bool,
    function: bool,
    promise: bool,
    await_state: bool,
    iterator: bool,
    collection: bool,
    string: bool,
    v128: bool,
    environment: bool,
    symbol: bool,
    wasm_gc: bool,
}

impl DirectFlags {
    fn of(identity: Value) -> Self {
        Self {
            array: identity.direct_array_index().is_some(),
            object: identity.direct_object_index().is_some(),
            function: identity.direct_function_index().is_some(),
            promise: identity.direct_promise_index().is_some(),
            await_state: identity.direct_await_index().is_some(),
            iterator: identity.direct_iterator_index().is_some(),
            collection: identity.direct_collection_index().is_some(),
            string: identity.direct_string_index().is_some(),
            v128: identity.direct_v128_index().is_some(),
            environment: identity.direct_environment_index().is_some(),
            symbol: identity.direct_symbol_index().is_some(),
            wasm_gc: identity.direct_wasm_gc_index().is_some(),
        }
    }

    /// The cell kinds that the first records of `live_cell_kind` name.
    fn early_cell_kind(&self) -> Option<usize> {
        if self.wasm_gc {
            Some(CellKind::WasmGc as usize)
        } else if self.symbol {
            Some(CellKind::Symbol as usize)
        } else if self.environment {
            Some(CellKind::Environment as usize)
        } else if self.v128 {
            Some(CellKind::WasmV128 as usize)
        } else if self.string {
            Some(CellKind::String as usize)
        } else if self.iterator {
            Some(CellKind::Iterator as usize)
        } else {
            None
        }
    }

    /// The variant names that the first records of `live_cell_variant_name` name.
    fn early_variant_name(&self) -> Option<&'static str> {
        if self.wasm_gc {
            Some("wasm_gc")
        } else if self.symbol {
            Some("symbol")
        } else if self.environment {
            Some("environment")
        } else if self.v128 {
            Some("wasm_v128")
        } else if self.object {
            Some("object")
        } else if self.array {
            Some("array")
        } else {
            None
        }
    }

    /// The variant names of the async and iterator records, which follow the early ones.
    fn async_variant_name(&self) -> Option<&'static str> {
        if self.function {
            Some("function")
        } else if self.promise {
            Some("promise")
        } else if self.await_state {
            Some("await_state")
        } else if self.iterator {
            Some("iterator")
        } else {
            None
        }
    }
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
        let mut occupied_slots = 0;
        let mut direct_records = 0;
        let mut object_headers = 0;
        let mut embedded_object_headers = 0;
        // Every function is a record, so no object header is boxed.
        let boxed_object_headers = 0;
        let mut object_property_counts_by_width = Vec::new();
        let mut cell_counts = [0; CellKind::COUNT];
        let mut cell_variant_counts = BTreeMap::new();
        let mut live_property_used_values = 0;
        let mut live_property_capacity_values = 0;
        let mut live_property_used_values_by_width = Vec::new();
        let mut live_property_capacity_values_by_width = Vec::new();
        let mut dense_array_elements_bytes = 0;
        let mut dense_array_headers_bytes = 0;
        let mut dense_array_backing_count = 0;
        let mut string_buffers_bytes = 0;
        let mut string_buffer_count = 0;
        let mut other_cell_payload_bytes = 0;
        let mut environment_logical_slots = 0;
        let mut environment_storage_bytes = 0;
        let mut environment_sparse_count = 0;
        let mut array_identities = HashSet::new();
        let mut string_identities = HashSet::new();
        let mut array_buffer_bytes = 0;
        let mut array_buffer_store_bytes = 0;
        let mut buffer_identities = HashSet::new();
        self.for_each_live_value(|identity| {
            occupied_slots += 1;
            let object_record = self.object_record(identity);
            let direct_array = identity.direct_array_index().is_some();
            let cell = self.get(identity);
            if let Some(crate::heap::EnvironmentRecord { slots, .. }) = self.environment(identity) {
                environment_logical_slots += slots.len();
                environment_storage_bytes += slots.0.allocated_bytes();
                environment_sparse_count += usize::from(slots.dense().is_none());
            }
            let array = self.array(identity);
            let direct_object = identity.direct_object_index().is_some();
            let direct_function = identity.direct_function_index().is_some();
            let direct_promise = identity.direct_promise_index().is_some();
            let direct_await = identity.direct_await_index().is_some();
            let direct_iterator = identity.direct_iterator_index().is_some();
            let direct_collection = identity.direct_collection_index().is_some();
            let direct_string = identity.direct_string_index().is_some();
            let direct_v128 = identity.direct_v128_index().is_some();
            let direct_environment = identity.direct_environment_index().is_some();
            let direct_symbol = identity.direct_symbol_index().is_some();
            let direct_wasm_gc = identity.direct_wasm_gc_index().is_some();
            direct_records += usize::from(
                direct_object
                    || direct_array
                    || direct_function
                    || direct_promise
                    || direct_await
                    || direct_iterator
                    || direct_collection
                    || direct_string
                    || direct_v128
                    || direct_environment
                    || direct_symbol
                    || direct_wasm_gc,
            );
            let kind = self.live_cell_kind(identity, cell);
            cell_counts[kind] += 1;
            let variant_name = self.live_cell_variant_name(identity, cell);
            *cell_variant_counts.entry(variant_name).or_insert(0usize) += 1;
            let object = object_record.or_else(|| self.object(identity));
            if let Some(object) = object {
                object_headers += 1;
                let property_width = self.properties.len(object.properties());
                object_property_counts_by_width.resize(
                    object_property_counts_by_width
                        .len()
                        .max(property_width + 1),
                    0,
                );
                object_property_counts_by_width[property_width] += 1;
                embedded_object_headers += 1;
                if !object.properties().has_inline_property_storage() {
                    let (used, capacity) = self.properties.vector_stats(object.properties());
                    live_property_used_values += used;
                    live_property_capacity_values += capacity;
                    live_property_used_values_by_width.resize(
                        live_property_used_values_by_width
                            .len()
                            .max(property_width + 1),
                        0,
                    );
                    live_property_capacity_values_by_width.resize(
                        live_property_capacity_values_by_width
                            .len()
                            .max(property_width + 1),
                        0,
                    );
                    live_property_used_values_by_width[property_width] += used;
                    live_property_capacity_values_by_width[property_width] += capacity;
                }
            }
            let payload_bytes = if direct_object {
                object_record.map_or(0, Object::allocated_extra_bytes)
            } else if let Some(array) = array {
                array.allocated_extra_bytes() + array.elements().capacity() * size_of::<Value>()
            } else if direct_function {
                self.function(identity)
                    .map_or(0, |function| function.object.allocated_extra_bytes())
            } else if direct_promise {
                self.promise(identity)
                    .map_or(0, |promise| promise.object.allocated_extra_bytes())
            } else if direct_wasm_gc {
                self.wasm_gc(identity)
                    .map_or(0, WasmGcRecord::allocated_bytes)
            } else if direct_symbol {
                self.symbol_data(identity)
                    .and_then(|symbol| symbol.description.as_ref())
                    .map_or(0, |description| description.len())
            } else if direct_iterator {
                self.iterator(identity)
                    .map_or(0, |iterator| iterator.object.allocated_extra_bytes())
            } else if direct_collection {
                self.collection(identity).map_or(0, |collection| {
                    collection.object.allocated_extra_bytes() + collection.entries.payload_bytes()
                })
            } else if let Some(string) = self.string(identity) {
                string.existing_capacity()
            } else {
                cell.map_or(0, Self::cell_payload_bytes)
            };
            if let Some(value) = self.string(identity) {
                other_cell_payload_bytes += payload_bytes.saturating_sub(value.existing_capacity());
                let (units, host) = value.memory_parts();
                // Inline text (`Short`) owns no buffer of its own.
                if units.1 > 0 && string_identities.insert(units.0) {
                    string_buffers_bytes += units.1;
                    string_buffer_count += 1;
                }
                if let Some(host) = host
                    && string_identities.insert(host.0)
                {
                    string_buffers_bytes += host.1;
                    string_buffer_count += 1;
                }
            } else if let Some(array) = array {
                let elements = array.elements();
                let element_bytes = elements.value_bytes();
                other_cell_payload_bytes += payload_bytes.saturating_sub(element_bytes);
                let identity = elements.as_ptr() as usize;
                let allocated_bytes = elements.allocated_bytes();
                if allocated_bytes != 0 && array_identities.insert(identity) {
                    dense_array_elements_bytes += element_bytes;
                    dense_array_headers_bytes += allocated_bytes - element_bytes;
                    dense_array_backing_count += 1;
                }
            } else if let Some(Cell::ArrayBuffer { bytes, .. }) = cell {
                other_cell_payload_bytes += payload_bytes.saturating_sub(bytes.capacity());
                if buffer_identities.insert(bytes.as_ptr() as usize) {
                    array_buffer_bytes += bytes.len();
                    array_buffer_store_bytes += bytes.capacity();
                }
            } else {
                other_cell_payload_bytes += payload_bytes;
            }
        });
        let cell_payload_bytes = other_cell_payload_bytes
            + dense_array_elements_bytes
            + dense_array_headers_bytes
            + string_buffers_bytes;
        let (property_arena_values_bytes, property_arena_metadata_bytes) =
            self.properties.memory_breakdown();
        let (property_arena_used_values, property_arena_capacity_values, _) =
            self.properties.stats();
        let sparse_array_sidecar_bytes = self.sparse_arrays.as_ref().map_or(0, |arrays| {
            arrays.capacity() * size_of::<(Value, super::SparseElements)>()
                + arrays
                    .values()
                    .map(|elements| elements.values.capacity() * size_of::<(usize, Value)>())
                    .sum::<usize>()
        });
        HeapMemoryComposition {
            cell_counts,
            cell_variant_names: cell_variant_counts.keys().copied().collect(),
            cell_variant_counts: cell_variant_counts.values().copied().collect(),
            slot_arena_reserved_bytes: self.slots.capacity() * size_of::<Slot>(),
            object_record_reserved_bytes: self.object_records.allocated_bytes(),
            object_record_reusable_ids: self.object_records.reusable_ids(),
            object_record_allocation_scan_cursor: self.object_records.allocation_scan_cursor(),
            array_record_reserved_bytes: self.array_records.allocated_bytes(),
            array_record_reusable_ids: self.array_records.reusable_ids(),
            array_record_allocation_scan_cursor: self.array_records.allocation_scan_cursor(),
            function_record_reserved_bytes: self.function_records.allocated_bytes(),
            promise_record_reserved_bytes: self.promise_records.allocated_bytes(),
            await_record_reserved_bytes: self.await_records.allocated_bytes(),
            iterator_record_reserved_bytes: self.iterator_records.allocated_bytes(),
            collection_record_reserved_bytes: self.collection_records.allocated_bytes(),
            string_record_reserved_bytes: self.string_records.allocated_bytes()
                + self.small_string_bytes(),
            v128_record_reserved_bytes: self.v128_records.allocated_bytes(),
            v128_record_used_bytes: self.v128_records.live_count() * crate::wasm::V128_BYTES,
            legacy_cell_record_reserved_bytes: 0,
            free_slot_metadata_bytes: self.free_by_slab.capacity() * size_of::<FreeSlotBitmap>()
                + self.free_slabs.capacity() * size_of::<u32>(),
            slot_size_bytes: size_of::<Slot>(),
            cell_size_bytes: size_of::<Cell>(),
            object_header_size_bytes: size_of::<Object>(),
            occupied_slots,
            direct_records,
            object_headers,
            embedded_object_headers,
            boxed_object_headers,
            boxed_object_header_bytes: boxed_object_headers * size_of::<Object>(),
            object_property_counts_by_width,
            inline_property_attribution_bytes: embedded_object_headers
                * INLINE_PROPERTY_COUNT
                * size_of::<Value>(),
            property_arena_used_values,
            property_arena_capacity_values,
            live_property_used_values,
            live_property_capacity_values,
            live_property_used_values_by_width,
            live_property_capacity_values_by_width,
            property_arena_values_bytes,
            property_arena_metadata_bytes,
            dense_array_elements_bytes,
            dense_array_headers_bytes,
            dense_array_backing_count,
            sparse_array_sidecar_bytes,
            string_buffers_bytes,
            string_buffer_count,
            array_buffer_bytes,
            array_buffer_store_bytes,
            cell_payload_bytes,
            other_cell_payload_bytes,
            environment_logical_slots,
            environment_storage_bytes,
            environment_sparse_count,
            profile_instrumentation_bytes: {
                #[cfg(feature = "profile-memory")]
                {
                    self.memory_profile.memory_bytes()
                }
                #[cfg(not(feature = "profile-memory"))]
                {
                    0
                }
            },
        }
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
