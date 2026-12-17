//! The live-value pass of `Heap::memory_composition`: every live value is counted into the
//! composition once, and the record spaces and property arenas are read off the heap at the end.
use crate::heap::{EnvironmentRead, RunRead};
use super::*;
use super::super::collection_entries::payload_bytes_of;
use crate::heap::{
    ArrayObject, EnvironmentRecord, FreeSlotBitmap, Object, Slot, SparseElements, SymbolData,
};
use crate::value_vec::INLINE_PROPERTY_COUNT;
use crate::vm::wtf16::Units;
use std::collections::{BTreeMap, HashSet};

impl HeapMemoryComposition {
    /// A composition with nothing counted: where a census starts.
    const EMPTY: Self = Self {
        cell_counts: [0; CellKind::COUNT],
        cell_variant_names: Vec::new(),
        cell_variant_counts: Vec::new(),
        slot_arena_reserved_bytes: 0,
        object_record_reserved_bytes: 0,
        object_record_reusable_ids: 0,
        object_record_allocation_scan_cursor: 0,
        array_record_reserved_bytes: 0,
        array_record_reusable_ids: 0,
        array_record_allocation_scan_cursor: 0,
        function_record_reserved_bytes: 0,
        promise_record_reserved_bytes: 0,
        await_record_reserved_bytes: 0,
        iterator_record_reserved_bytes: 0,
        collection_record_reserved_bytes: 0,
        string_record_reserved_bytes: 0,
        v128_record_reserved_bytes: 0,
        v128_record_used_bytes: 0,
        legacy_cell_record_reserved_bytes: 0,
        free_slot_metadata_bytes: 0,
        slot_size_bytes: 0,
        cell_size_bytes: 0,
        object_header_size_bytes: 0,
        occupied_slots: 0,
        direct_records: 0,
        object_headers: 0,
        embedded_object_headers: 0,
        // Every function is a record, so no object header is boxed.
        boxed_object_headers: 0,
        boxed_object_header_bytes: 0,
        object_property_counts_by_width: Vec::new(),
        inline_property_attribution_bytes: 0,
        property_arena_used_values: 0,
        property_arena_capacity_values: 0,
        live_property_used_values: 0,
        live_property_capacity_values: 0,
        live_property_used_values_by_width: Vec::new(),
        live_property_capacity_values_by_width: Vec::new(),
        property_arena_values_bytes: 0,
        property_arena_metadata_bytes: 0,
        dense_array_elements_bytes: 0,
        dense_array_headers_bytes: 0,
        dense_array_backing_count: 0,
        sparse_array_sidecar_bytes: 0,
        string_buffers_bytes: 0,
        string_buffer_count: 0,
        array_buffer_bytes: 0,
        array_buffer_store_bytes: 0,
        cell_payload_bytes: 0,
        other_cell_payload_bytes: 0,
        environment_logical_slots: 0,
        environment_storage_bytes: 0,
        environment_sparse_count: 0,
        profile_instrumentation_bytes: 0,
    };
}

/// The composition under construction, with the identities whose shared storage is charged.
pub(super) struct LiveCensus {
    composition: HeapMemoryComposition,
    cell_variant_counts: BTreeMap<&'static str, usize>,
    array_identities: crate::bitset::BitSet,
    string_identities: HashSet<*const ()>,
    buffer_identities: HashSet<*const ()>,
}

impl LiveCensus {
    #[inline]
    pub(super) fn new() -> Self {
        Self {
            composition: HeapMemoryComposition::EMPTY,
            cell_variant_counts: BTreeMap::new(),
            array_identities: crate::bitset::BitSet::default(),
            string_identities: HashSet::new(),
            buffer_identities: HashSet::new(),
        }
    }

    /// Counts one live value: its slot, its record, its cell kind and variant, its object header
    /// and properties, and the payload and shared storage it owns.
    pub(super) fn count_value(&mut self, heap: &Heap, identity: Value) {
        self.composition.occupied_slots += 1;
        let flags = DirectFlags::of(identity);
        let object_record = heap.object_record(identity);
        let cell = heap.get(identity);
        let array = heap.array(identity);
        // SAFETY: string Values come only from `alloc_string` and stay live while reachable.
        let string = identity
            .direct_string_index()
            .and_then(|record| unsafe { heap.existing_record_units(record) });
        self.count_environment(heap, identity);
        self.composition.direct_records += usize::from(names_direct_record(&flags));
        let kind = heap.live_cell_kind(identity, cell);
        self.composition.cell_counts[kind] += 1;
        let variant_name = heap.live_cell_variant_name(identity, cell);
        *self
            .cell_variant_counts
            .entry(variant_name)
            .or_insert(0usize) += 1;
        if let Some(object) = object_record.or_else(|| heap.object(identity)) {
            self.count_object_header(heap, object);
        }
        let payload =
            live_payload_bytes(heap, identity, &flags, object_record, array, cell, string);
        self.count_storage(heap, payload, string, array, cell);
    }

    fn count_environment(&mut self, heap: &Heap, identity: Value) {
        if let Some(EnvironmentRecord { slots, .. }) = heap.environment(identity) {
            let runs = &heap.environment_runs;
            self.composition.environment_logical_slots += runs.len(*slots);
            self.composition.environment_storage_bytes += runs.allocated_bytes(*slots);
            self.composition.environment_sparse_count += usize::from(!runs.is_dense(*slots));
        }
    }

    fn count_object_header(&mut self, heap: &Heap, object: &Object) {
        self.composition.sparse_array_sidecar_bytes +=
            object.sparse(heap.extras_arena()).map_or(0, SparseElements::allocated_bytes);
        let width = heap.properties.len(object.properties(heap.extras_arena()));
        self.composition.object_headers += 1;
        self.composition.embedded_object_headers += 1;
        add_at_width(
            &mut self.composition.object_property_counts_by_width,
            width,
            1,
        );
        if !object.properties(heap.extras_arena()).has_inline_property_storage() {
            let (used, capacity) = heap.properties.vector_stats(object.properties(heap.extras_arena()));
            let composition = &mut self.composition;
            composition.live_property_used_values += used;
            composition.live_property_capacity_values += capacity;
            add_at_width(
                &mut composition.live_property_used_values_by_width,
                width,
                used,
            );
            add_at_width(
                &mut composition.live_property_capacity_values_by_width,
                width,
                capacity,
            );
        }
    }

    /// Charges a value's payload to the storage it shares: a string buffer, an array's
    /// elements, or an ArrayBuffer's backing store, each once per identity.
    fn count_storage(
        &mut self,
        heap: &Heap,
        payload: usize,
        string: Option<Units<'_>>,
        array: Option<&ArrayObject>,
        cell: Option<&Cell>,
    ) {
        if let Some(units) = string {
            self.count_string_storage(units);
        } else if let Some(array) = array {
            self.count_array_storage(heap, array, payload);
        } else if let Some(Cell::ArrayBuffer { bytes, .. }) = cell {
            self.composition.other_cell_payload_bytes += payload.saturating_sub(bytes.capacity());
            if self.buffer_identities.insert(bytes.as_ptr().cast()) {
                self.composition.array_buffer_bytes += bytes.len();
                self.composition.array_buffer_store_bytes += bytes.capacity();
            }
        } else {
            self.composition.other_cell_payload_bytes += payload;
        }
    }

    /// Charges the arena run a string's units are read from in place, once per run.
    fn count_string_storage(&mut self, units: Units<'_>) {
        let (start, bytes) = units_run(units);
        if bytes > 0 && self.string_identities.insert(start) {
            self.count_string_buffer(bytes);
        }
    }

    fn count_string_buffer(&mut self, bytes: usize) {
        self.composition.string_buffers_bytes += bytes;
        self.composition.string_buffer_count += 1;
    }

    fn count_array_storage(&mut self, heap: &Heap, array: &ArrayObject, payload: usize) {
        let Some(elements) = array.elements_if_backed(heap.extras_arena()) else {
            self.composition.other_cell_payload_bytes += payload;
            return;
        };
        let element_bytes = heap.element_arena().value_bytes(elements.run()).len();
        self.composition.other_cell_payload_bytes += payload.saturating_sub(element_bytes);
        let allocated_bytes = elements.allocated_bytes(heap.element_arena());
        if allocated_bytes != 0 && self.array_identities.insert_growing(elements.run().raw() as usize) {
            let composition = &mut self.composition;
            composition.dense_array_elements_bytes += element_bytes;
            composition.dense_array_headers_bytes += allocated_bytes - element_bytes;
            composition.dense_array_backing_count += 1;
        }
    }

    /// The composition with the record spaces, property arenas and sidecars read off the heap.
    pub(super) fn finish(self, heap: &Heap) -> HeapMemoryComposition {
        let Self {
            mut composition,
            cell_variant_counts,
            ..
        } = self;
        composition.cell_variant_names = cell_variant_counts.keys().copied().collect();
        composition.cell_variant_counts = cell_variant_counts.values().copied().collect();
        composition.cell_payload_bytes = composition.other_cell_payload_bytes
            + composition.dense_array_elements_bytes
            + composition.dense_array_headers_bytes
            + composition.string_buffers_bytes;
        composition.inline_property_attribution_bytes =
            composition.embedded_object_headers * INLINE_PROPERTY_COUNT * size_of::<Value>();
        composition.profile_instrumentation_bytes = profile_instrumentation_bytes(heap);
        set_record_spaces(heap, &mut composition);
        set_property_and_sidecar_bytes(heap, &mut composition);
        composition
    }
}

/// Whether the identity names a direct record of any family, which the census counts.
fn names_direct_record(flags: &DirectFlags) -> bool {
    [
        flags.array,
        flags.object,
        flags.function,
        flags.promise,
        flags.await_state,
        flags.iterator,
        flags.collection,
        flags.string,
        flags.v128,
        flags.environment,
        flags.symbol,
        flags.wasm_gc,
    ]
    .contains(&true)
}

/// Adds `amount` to the bucket `width` of a per-width table, growing the table to reach it.
fn add_at_width(buckets: &mut Vec<usize>, width: usize, amount: usize) {
    if buckets.len() <= width {
        buckets.resize(width + 1, 0);
    }
    buckets[width] += amount;
}

/// The payload bytes a live value owns beyond its slot and header: its record's extra storage,
/// or its string, array, or cell payload.
fn live_payload_bytes(
    heap: &Heap,
    identity: Value,
    flags: &DirectFlags,
    object_record: Option<&Object>,
    array: Option<&ArrayObject>,
    cell: Option<&Cell>,
    string: Option<Units<'_>>,
) -> usize {
    if flags.object {
        object_record.map_or(0, |object| object.allocated_extra_bytes(heap.extras_arena()))
    } else if let Some(array) = array {
        array.allocated_extra_bytes(heap.extras_arena())
            + array
                .elements_if_backed(heap.extras_arena())
                .map_or(0, |elements| elements.capacity(heap.element_arena()) * size_of::<Value>())
    } else if let Some(bytes) = record_payload_bytes(heap, identity, flags) {
        bytes
    } else if let Some(units) = string {
        units_run(units).1
    } else {
        cell.map_or(0, |cell| Heap::cell_payload_bytes(cell, &heap.extras_arena, &heap.promise_rare))
    }
}

/// The extra bytes of a direct record whose payload is held by its own record, for the families
/// that are not objects or arrays; `None` for every other value.
fn record_payload_bytes(heap: &Heap, identity: Value, flags: &DirectFlags) -> Option<usize> {
    let bytes = if flags.function {
        heap.function(identity)
            .map_or(0, |function| function.object.allocated_extra_bytes(heap.extras_arena()))
    } else if flags.promise {
        heap.promise(identity)
            .map_or(0, |promise| promise.object.allocated_extra_bytes(heap.extras_arena()))
    } else if flags.wasm_gc {
        heap.wasm_gc(identity)
            .map_or(0, |record| record.fields().allocated_bytes())
    } else if flags.symbol {
        heap.symbol_data(identity)
            .map_or(0, SymbolData::description_units)
    } else if flags.iterator {
        heap.iterator(identity)
            .map_or(0, |iterator| iterator.object.allocated_extra_bytes(heap.extras_arena()))
    } else if flags.collection {
        heap.collection(identity).map_or(0, |collection| {
            collection.object.allocated_extra_bytes(heap.extras_arena()) + payload_bytes_of(&collection.entries)
        })
    } else {
        return None;
    };
    Some(bytes)
}

fn profile_instrumentation_bytes(_heap: &Heap) -> usize {
    0
}

/// Sets the slot arena's and every record space's reserved bytes and id bookkeeping.
fn set_record_spaces(heap: &Heap, composition: &mut HeapMemoryComposition) {
    composition.slot_arena_reserved_bytes = heap.slots.capacity() * size_of::<Slot>();
    composition.object_record_reserved_bytes = heap.object_records.allocated_bytes();
    composition.object_record_reusable_ids = heap.object_records.reusable_ids();
    composition.object_record_allocation_scan_cursor = heap.object_records.allocation_scan_cursor();
    composition.array_record_reserved_bytes = heap.array_records.allocated_bytes();
    composition.array_record_reusable_ids = heap.array_records.reusable_ids();
    composition.array_record_allocation_scan_cursor = heap.array_records.allocation_scan_cursor();
    composition.function_record_reserved_bytes = heap.function_records.allocated_bytes();
    composition.promise_record_reserved_bytes = heap.promise_records.allocated_bytes();
    composition.await_record_reserved_bytes = heap.await_records.allocated_bytes();
    composition.iterator_record_reserved_bytes = heap.iterator_records.allocated_bytes();
    composition.collection_record_reserved_bytes = heap.collection_records.allocated_bytes();
    composition.string_record_reserved_bytes =
        heap.string_records.allocated_bytes() + heap.small_string_bytes();
    composition.v128_record_reserved_bytes = heap.v128_records.allocated_bytes();
    composition.v128_record_used_bytes = heap.v128_records.live_count() * crate::wasm::V128_BYTES;
    composition.free_slot_metadata_bytes = heap.free_by_slab.capacity()
        * size_of::<FreeSlotBitmap>()
        + heap.free_slabs.capacity() * size_of::<u32>();
    composition.slot_size_bytes = size_of::<Slot>();
    composition.cell_size_bytes = size_of::<Cell>();
    composition.object_header_size_bytes = size_of::<Object>();
}

/// Sets the property arena's used and capacity values and bytes.
fn set_property_and_sidecar_bytes(heap: &Heap, composition: &mut HeapMemoryComposition) {
    let (values_bytes, metadata_bytes) = heap.properties.memory_breakdown();
    let (used_values, capacity_values, _) = heap.properties.stats();
    composition.property_arena_values_bytes = values_bytes;
    composition.property_arena_metadata_bytes = metadata_bytes;
    composition.property_arena_used_values = used_values;
    composition.property_arena_capacity_values = capacity_values;
}

/// The start and byte length of the arena run `units` are read from.
fn units_run(units: Units<'_>) -> (*const (), usize) {
    match units {
        Units::Ascii(bytes) | Units::Latin1(bytes) => (bytes.as_ptr().cast(), bytes.len()),
        Units::Wide(wide) => (wide.as_ptr().cast(), size_of_val(wide)),
    }
}
