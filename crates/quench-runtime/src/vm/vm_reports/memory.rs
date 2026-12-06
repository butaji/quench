//! Memory reports of a VM: the `quench-memory` and `quench-memory-composition` JSON lines,
//! written in pieces so that each line keeps one object.

use super::*;

/// Bytes of the side tables a VM keeps beside its heap.
struct SideTableBytes {
    shape_table: usize,
    shape_lookup: usize,
    transition_table: usize,
    descriptor_table: usize,
    cache_table: usize,
    atom_table: usize,
    frame: usize,
}

impl SideTableBytes {
    /// The VM-side metadata the composition report accounts for.
    fn total(&self) -> usize {
        self.shape_table
            + self.shape_lookup
            + self.transition_table
            + self.descriptor_table
            + self.cache_table
            + self.atom_table
            + self.frame
    }
}

/// The runtime bytes the composition report accounts: heap records and payloads, then the VM's side tables.
fn accounted_runtime_bytes(heap: &crate::HeapMemoryComposition, sides: &SideTableBytes) -> usize {
    heap.slot_arena_reserved_bytes
        + heap.object_record_reserved_bytes
        + heap.array_record_reserved_bytes
        + heap.function_record_reserved_bytes
        + heap.promise_record_reserved_bytes
        + heap.await_record_reserved_bytes
        + heap.iterator_record_reserved_bytes
        + heap.string_record_reserved_bytes
        + heap.v128_record_reserved_bytes
        + heap.legacy_cell_record_reserved_bytes
        + heap.free_slot_metadata_bytes
        + heap.property_arena_values_bytes
        + heap.property_arena_metadata_bytes
        + heap.cell_payload_bytes
        + heap.array_buffer_store_bytes
        + heap.boxed_object_header_bytes
        + heap.sparse_array_sidecar_bytes
        + sides.total()
}

/// The composition line's records section, from the slot arena through the string records.
fn write_composition_records(heap: &crate::HeapMemoryComposition) {
    eprint!(
        "\"slot_arena_reserved_bytes\":{},\"object_record_reserved_bytes\":{},\"object_record_reusable_ids\":{},\"object_record_allocation_scan_cursor\":{},\"array_record_reserved_bytes\":{},\"array_record_reusable_ids\":{},\"array_record_allocation_scan_cursor\":{},\"function_record_reserved_bytes\":{},\"promise_record_reserved_bytes\":{},\"await_record_reserved_bytes\":{},\"iterator_record_reserved_bytes\":{},\"string_record_reserved_bytes\":{},",
        heap.slot_arena_reserved_bytes,
        heap.object_record_reserved_bytes,
        heap.object_record_reusable_ids,
        heap.object_record_allocation_scan_cursor,
        heap.array_record_reserved_bytes,
        heap.array_record_reusable_ids,
        heap.array_record_allocation_scan_cursor,
        heap.function_record_reserved_bytes,
        heap.promise_record_reserved_bytes,
        heap.await_record_reserved_bytes,
        heap.iterator_record_reserved_bytes,
        heap.string_record_reserved_bytes,
    );
}

/// The composition line's object and property section.
fn write_composition_objects(heap: &crate::HeapMemoryComposition) {
    eprint!(
        "\"v128_record_reserved_bytes\":{},\"v128_record_used_bytes\":{},\"legacy_cell_record_reserved_bytes\":{},\"free_slot_metadata_bytes\":{},\"object_headers\":{},\"embedded_object_headers\":{},\"boxed_object_headers\":{},\"boxed_object_header_bytes\":{},\"object_property_counts_by_width\":{:?},\"inline_property_attribution_bytes_overlapping_slots\":{},\"object_header_size_bytes\":{},\"cell_size_bytes\":{},\"slot_size_bytes\":{},\"property_arena_values_bytes\":{},\"property_arena_metadata_bytes\":{},\"property_arena_used_values\":{},\"property_arena_capacity_values\":{},\"live_property_used_values\":{},\"live_property_capacity_values\":{},\"live_property_used_values_by_width\":{:?},\"live_property_capacity_values_by_width\":{:?},",
        heap.v128_record_reserved_bytes,
        heap.v128_record_used_bytes,
        heap.legacy_cell_record_reserved_bytes,
        heap.free_slot_metadata_bytes,
        heap.object_headers,
        heap.embedded_object_headers,
        heap.boxed_object_headers,
        heap.boxed_object_header_bytes,
        heap.object_property_counts_by_width,
        heap.inline_property_attribution_bytes,
        heap.object_header_size_bytes,
        heap.cell_size_bytes,
        heap.slot_size_bytes,
        heap.property_arena_values_bytes,
        heap.property_arena_metadata_bytes,
        heap.property_arena_used_values,
        heap.property_arena_capacity_values,
        heap.live_property_used_values,
        heap.live_property_capacity_values,
        heap.live_property_used_values_by_width,
        heap.live_property_capacity_values_by_width,
    );
}

/// The composition line's array, string and cell payload section.
fn write_composition_payloads(heap: &crate::HeapMemoryComposition) {
    eprint!(
        "\"dense_array_elements_bytes\":{},\"dense_array_headers_bytes\":{},\"dense_array_backing_count\":{},\"sparse_array_sidecar_bytes\":{},\"string_buffers_bytes\":{},\"string_buffer_count\":{},\"other_cell_payload_bytes\":{},\"cell_payload_total_bytes\":{},",
        heap.dense_array_elements_bytes,
        heap.dense_array_headers_bytes,
        heap.dense_array_backing_count,
        heap.sparse_array_sidecar_bytes,
        heap.string_buffers_bytes,
        heap.string_buffer_count,
        heap.other_cell_payload_bytes,
        heap.cell_payload_bytes,
    );
}

impl Vm {
    /// `report_memory`: the heap line, the shape line, and the field and method cache line,
    /// followed by the memory profile and the composition snapshot.
    pub(super) fn report_memory(&self, phase: &str) {
        let cell_counts = self.core.heap.cell_counts();
        let live_payload_bytes = self.core.heap.live_payload_bytes();
        self.write_heap_memory(phase, &cell_counts);
        self.write_shape_memory();
        self.write_field_memory();
        self.write_method_memory();
        self.core.heap.memory_profile().report(
            phase,
            cell_counts,
            live_payload_bytes,
            &self.core.heap,
        );
        self.report_memory_snapshot(phase);
    }

    /// The first piece of the memory line: the heap's slots, properties and elements.
    fn write_heap_memory(&self, phase: &str, cell_counts: &[usize; CellKind::COUNT]) {
        let (
            slots,
            slot_bytes,
            free_bytes,
            cell_bytes,
            property_values,
            property_capacity,
            property_free,
        ) = self.core.heap.memory_stats();
        let (live_property_values, live_property_capacity) = self.core.heap.live_property_stats();
        let (
            inline_property_values,
            narrowable_inline_property_values,
            out_of_line_property_values,
            narrowable_out_of_line_property_values,
        ) = self.core.heap.live_property_narrow_stats();
        let (array_elements, array_capacity) = self.core.heap.array_element_stats();
        let (dense_array_values, narrowable_dense_array_values) =
            self.core.heap.dense_array_element_narrow_stats();
        eprint!(
            "{{\"kind\":\"quench-memory\",\"phase\":\"{phase}\",\"heap_slots\":{slots},\"slot_bytes\":{slot_bytes},\"free_bytes\":{free_bytes},\"cell_bytes\":{cell_bytes},\"cell_counts\":{cell_counts:?},\"property_values\":{property_values},\"property_capacity\":{property_capacity},\"property_free_ranges\":{property_free},\"live_property_values\":{live_property_values},\"live_property_capacity\":{live_property_capacity},\"inline_property_values\":{inline_property_values},\"narrowable_inline_property_values\":{narrowable_inline_property_values},\"out_of_line_property_values\":{out_of_line_property_values},\"narrowable_out_of_line_property_values\":{narrowable_out_of_line_property_values},\"array_elements\":{array_elements},\"array_capacity\":{array_capacity},\"dense_array_values\":{dense_array_values},\"narrowable_dense_array_values\":{narrowable_dense_array_values},"
        );
    }

    /// The second piece: shape and transition tables, and the frames.
    fn write_shape_memory(&self) {
        let max_shape_width = self
            .shapes
            .iter()
            .map(|shape| shape.storage_len())
            .max()
            .unwrap_or(0);
        let frame_bytes: usize = self
            .frames
            .iter()
            .chain(&self.call_stack.frame_pool)
            .map(|frame| {
                frame.locals.capacity() * size_of::<Value>()
                    + frame.registers.capacity() * size_of::<Value>()
            })
            .sum();
        eprint!(
            "\"shapes\":{},\"shape_capacity\":{},\"max_shape_width\":{max_shape_width},\"shape_bytes\":{},\"shape_lookup_index_payload_bytes\":{},\"transitions\":{},\"transition_bytes\":{},\"frame_bytes\":{frame_bytes},",
            self.shape_state.shapes.len(),
            self.shape_state.shapes.capacity(),
            self.shape_table_bytes(),
            self.shape_lookup_payload_bytes(),
            self.shape_state.transitions.len(),
            self.shape_state.transitions.bytes(),
        );
    }

    /// The third piece: field caches and the field-add cache.
    fn write_field_memory(&self) {
        let megamorphic_field_entries: usize = self
            .field_state
            .megamorphic_fields
            .iter()
            .map(FieldCacheSet::len)
            .sum();
        let max_megamorphic_field_entries = self
            .megamorphic_fields
            .iter()
            .map(FieldCacheSet::len)
            .max()
            .unwrap_or(0);
        let active_field_caches = self
            .field_caches
            .iter()
            .filter(|cache| cache.receiver != NO_FIELD_RECEIVER)
            .count();
        let (field_add_cache_entries, field_add_cache_depth_counts, field_add_set_occupancy) =
            self.field_add_census();
        let field_add_cache_bytes = self.field_state.field_add_indices.capacity_bytes()
            + self.field_add_set_bytes()
            + self.field_state.field_add_chains.bytes();
        eprint!(
            "\"field_cache_bytes\":{},\"field_cache_sites\":{},\"field_cache_site_capacity\":{},\"active_field_caches\":{active_field_caches},\"megamorphic_field_sites\":{},\"megamorphic_field_entries\":{megamorphic_field_entries},\"max_megamorphic_field_entries\":{max_megamorphic_field_entries},\"field_cache_data_bytes\":{},\"megamorphic_field_index_bytes\":{},\"field_add_index_bytes\":{},\"field_add_set_bytes\":{},\"field_add_sets\":{},\"field_add_cache_entries\":{field_add_cache_entries},\"field_add_cache_depth_counts\":{field_add_cache_depth_counts:?},\"field_add_set_occupancy\":{field_add_set_occupancy:?},",
            self.field_state.field_caches.capacity_bytes()
                + self.field_state.megamorphic_field_indices.capacity_bytes()
                + field_add_cache_bytes,
            self.field_state.field_caches.len(),
            self.field_state.field_caches.capacity(),
            self.field_state.megamorphic_fields.len(),
            self.field_state.field_caches.capacity_bytes(),
            self.field_state.megamorphic_field_indices.capacity_bytes(),
            self.field_state.field_add_indices.capacity_bytes(),
            self.field_add_set_bytes(),
            self.field_state.field_add_sets.len(),
        );
    }

    /// The last piece of the memory line: the method caches, which close the object.
    fn write_method_memory(&self) {
        eprintln!(
            "\"method_cache_bytes\":{},\"megamorphic_method_sites\":{}}}",
            self.field_state.method_caches.capacity_bytes(),
            self.field_state.megamorphic_methods.len(),
        );
    }

    /// The entry count, the depth histogram and the occupancy histogram of the field-add cache.
    fn field_add_census(
        &self,
    ) -> (
        usize,
        [usize; FIELD_ADD_CACHE_MAX_PROTO_DEPTH + 1],
        [usize; FIELD_ADD_CACHE_WAYS + 1],
    ) {
        let mut entries = 0usize;
        let mut depth_counts = [0usize; FIELD_ADD_CACHE_MAX_PROTO_DEPTH + 1];
        for set in &self.field_state.field_add_sets {
            for cache in set.entries() {
                entries += 1;
                depth_counts[usize::from(cache.prototype_depth)] += 1;
            }
        }
        let mut occupancy = [0usize; FIELD_ADD_CACHE_WAYS + 1];
        for set in &self.field_state.field_add_sets {
            occupancy[usize::from(set.len)] += 1;
        }
        (entries, depth_counts, occupancy)
    }

    /// The bytes of the field-add set table.
    fn field_add_set_bytes(&self) -> usize {
        self.field_state.field_add_sets.capacity() * size_of::<FieldAddCacheSet>()
    }

    /// The bytes of the shape table.
    fn shape_table_bytes(&self) -> usize {
        self.shape_state.shapes.capacity() * size_of::<Shape>()
    }

    /// The payload bytes of the shapes' lookup indexes.
    fn shape_lookup_payload_bytes(&self) -> usize {
        self.shape_state
            .shapes
            .iter()
            .filter_map(|shape| shape.lookup_index.get())
            .map(|index| index.payload_capacity_bytes())
            .sum::<usize>()
    }

    /// The side tables that the composition report accounts beside the heap.
    fn side_table_bytes(&self) -> SideTableBytes {
        SideTableBytes {
            shape_table: self.shape_table_bytes(),
            shape_lookup: self.shape_lookup_payload_bytes(),
            transition_table: self.shape_state.transitions.bytes(),
            descriptor_table: self.object_tables.descriptors.capacity()
                * size_of::<((Value, property_key::PropertyKey), PropertyAttributes)>(),
            cache_table: self.field_state.field_caches.capacity_bytes()
                + self.field_state.megamorphic_field_indices.capacity_bytes()
                + self.field_state.field_add_indices.capacity_bytes()
                + self.field_add_set_bytes()
                + self.field_state.method_caches.capacity_bytes(),
            atom_table: self.atom_state.atoms.capacity() * (size_of::<Atom>() + 1)
                + self.atom_state.atom_sequence.appended_record_bytes()
                + (0..self.atom_state.atom_sequence.appended_len())
                    .map(|offset| self.atom_state.atom_sequence.appended(offset).capacity())
                    .sum::<usize>(),
            frame: self
                .frames
                .iter()
                .chain(&self.call_stack.frame_pool)
                .map(|frame| {
                    frame.locals.capacity() * size_of::<Value>()
                        + frame.registers.capacity() * size_of::<Value>()
                        + frame.original_arguments.capacity() * size_of::<Value>()
                })
                .sum::<usize>(),
        }
    }

    /// `report_memory_snapshot`: the record pages, the environment storage line, then the
    /// composition line in pieces.
    pub(crate) fn report_memory_snapshot(&self, phase: &str) {
        self.core.heap.report_record_pages(phase);
        let heap = self.core.heap.memory_composition();
        let sides = self.side_table_bytes();
        self.write_environment_storage(phase, &heap);
        self.write_composition_head(phase, &heap);
        write_composition_records(&heap);
        write_composition_objects(&heap);
        write_composition_payloads(&heap);
        self.write_composition_vm(&heap, &sides);
        crate::report_allocator_memory(phase);
    }

    /// The environment storage line.
    fn write_environment_storage(&self, phase: &str, heap: &crate::HeapMemoryComposition) {
        eprintln!(
            "{{\"kind\":\"quench-environment-storage\",\"phase\":\"{phase}\",\"collection\":{},\"logical_slots\":{},\"storage_bytes\":{},\"sparse_count\":{}}}",
            self.core.heap.collection_count(),
            heap.environment_logical_slots,
            heap.environment_storage_bytes,
            heap.environment_sparse_count,
        );
    }

    /// The first piece of the composition line: the cells and the slot slabs.
    fn write_composition_head(&self, phase: &str, heap: &crate::HeapMemoryComposition) {
        let page_size = switches::memory_page_size();
        let (
            complete_slot_slabs,
            fully_free_slot_slabs,
            partial_slot_slabs,
            fully_empty_slot_pages,
        ) = self.core.heap.slot_slab_census(page_size);
        let fully_empty_slot_pages =
            fully_empty_slot_pages.map_or_else(|| "null".to_string(), |count| count.to_string());
        eprint!(
            "{{\"kind\":\"quench-memory-composition\",\"phase\":\"{phase}\",\"collection\":{},\"cell_kind_names\":{:?},\"cell_counts\":{:?},\"cell_variant_names\":{:?},\"cell_variant_counts\":{:?},\"occupied_slots\":{},\"complete_slot_slabs\":{complete_slot_slabs},\"fully_free_slot_slabs\":{fully_free_slot_slabs},\"partial_slot_slabs\":{partial_slot_slabs},\"fully_empty_slot_pages\":{fully_empty_slot_pages},",
            self.core.heap.collection_count(),
            CellKind::NAMES,
            heap.cell_counts,
            heap.cell_variant_names,
            heap.cell_variant_counts,
            heap.occupied_slots,
        );
    }

    /// The last piece of the composition line: the VM's side tables, and the totals.
    fn write_composition_vm(&self, heap: &crate::HeapMemoryComposition, sides: &SideTableBytes) {
        let accounted = accounted_runtime_bytes(heap, sides);
        eprintln!(
            "\"shape_table_bytes\":{},\"shape_count\":{},\"dictionary_shape_count\":{},\"shape_lookup_bytes\":{},\"transition_table_bytes\":{},\"descriptor_side_table_bytes\":{},\"cache_side_table_bytes\":{},\"atom_side_table_bytes\":{},\"frame_bytes\":{},\"profile_instrumentation_bytes\":{},\"accounted_runtime_bytes\":{accounted},\"accounted_with_profile_bytes\":{}}}",
            sides.shape_table,
            self.shape_state.shapes.len(),
            self.shape_state
                .shapes
                .iter()
                .filter(|shape| shape.is_dictionary())
                .count(),
            sides.shape_lookup,
            sides.transition_table,
            sides.descriptor_table,
            sides.cache_table,
            sides.atom_table,
            sides.frame,
            heap.profile_instrumentation_bytes,
            accounted + heap.profile_instrumentation_bytes,
        );
    }
}
