//! Diagnostic reports of a finished or running VM: the profile-gated and execution-end reports.

#[cfg(feature = "profile-aggregate")]
use super::vm_constants::REPORTED_DISPATCH_ROWS;
use super::*;

impl Vm {
    /// Diagnostic: general-loop dispatches by the register width of their function, since
    /// register liveness (and with it promotion and move coalescing) covers only functions
    /// whose registers fit a root mask.
    #[cfg(feature = "profile-aggregate")]
    pub(super) fn report_dispatch_by_register_width(&self) {
        let mut rows = Vec::new();
        for (program, functions) in self.profile.site_counts.iter().enumerate() {
            let Some(residual) = self.programs.residual(ProgramId::from_raw(program as u32)) else {
                continue;
            };
            for (function, sites) in functions.iter().enumerate() {
                let total: u64 = sites.iter().sum();
                if total == 0 {
                    continue;
                }
                let Some(code) = residual.function_get(function) else {
                    continue;
                };
                rows.push((
                    total,
                    code.registers,
                    code.local_atoms.len(),
                    program,
                    function,
                ));
            }
        }
        let all: u64 = rows.iter().map(|row| row.0).sum();
        let wide: u64 = rows
            .iter()
            .filter(|row| row.1 > crate::compile::liveness::ROOT_MAP_REGISTERS)
            .map(|row| row.0)
            .sum();
        rows.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
        eprintln!("register-width: dispatches {all}, in functions over the root mask {wide}");
        for (total, registers, locals, program, function) in
            rows.iter().take(REPORTED_DISPATCH_ROWS)
        {
            eprintln!(
                "  {total:>12} registers={registers} locals={locals} program={program} function={function}"
            );
        }
    }

    pub(super) fn report_execution(&mut self, program: &ResidualProgram) {
        self.report_bytecode();
        self.report_lane_plan();
        #[cfg(feature = "profile-field-primitives")]
        self.profile.field_primitives.report();
        #[cfg(feature = "profile-memory")]
        self.name_atom_memo.report_queries();
        #[cfg(feature = "profile-allocator")]
        self.report_allocator_if_enabled("complete");
        #[cfg(feature = "profile-gc-time")]
        self.report_gc_time_if_enabled();
        #[cfg(feature = "profile-aggregate")]
        if crate::trace::Channel::AllPrograms.on() {
            for index in 0..self.programs.len() {
                let id = ProgramId::from_raw(index as u32);
                if let Some(residual) = self.programs.get(id) {
                    eprintln!(
                        "{{\"kind\":\"quench-profile-program\",\"program_id\":{},\"source_name\":{:?}}}",
                        id.raw(),
                        residual.source_name,
                    );
                    self.profile.report(&self.heap, id.raw(), &residual);
                }
            }
            #[cfg(feature = "profile-memory")]
            self.report_memory_if_enabled("complete");
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        if self
            .profile
            .report_dispatch_census_if_enabled(ProgramId::MAIN.raw())
        {
            if crate::trace::Channel::Census.value() == Some("all") {
                self.report_dispatch_by_register_width();
            }
            self.profile
                .report_object_literal_sites(ProgramId::MAIN.raw(), program);
            #[cfg(feature = "profile-memory")]
            self.report_memory_if_enabled("complete");
            return;
        }
        self.profile
            .report(&self.heap, ProgramId::MAIN.raw(), program);
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("complete");
    }

    #[cfg(feature = "profile-allocator")]
    pub(super) fn report_allocator_if_enabled(&self, phase: &str) {
        if crate::trace::Channel::Allocator.on() {
            crate::report_allocator_memory(phase);
        }
    }

    #[cfg(feature = "profile-gc-time")]
    pub(super) fn report_gc_time_if_enabled(&self) {
        if !crate::trace::Channel::GcTime.on() {
            return;
        }
        let (_, collections, _, _, _, _) = self.heap.stats();
        let gc = self.heap.gc_profile();
        eprintln!(
            "{{\"kind\":\"quench-gc-time\",\"collections\":{collections},\"full_collections\":{},\"full_mark_nanos\":{},\"minor_mark_nanos\":{},\"mark_nanos\":{},\"sweep_nanos\":{},\"sweep_phase_nanos\":{:?},\"mark_clear_nanos\":{},\"vm_owner_edges_nanos\":{},\"vm_roots_nanos\":{},\"vm_shape_setup_nanos\":{},\"vm_after_nanos\":{}}}",
            gc.full_collections,
            gc.full_mark_nanos,
            gc.minor_mark_nanos,
            gc.mark_nanos,
            gc.sweep_nanos,
            gc.sweep_phase_nanos,
            gc.mark_clear_nanos,
            gc.vm_phase_nanos[0],
            gc.vm_phase_nanos[1],
            gc.vm_phase_nanos[2],
            gc.vm_phase_nanos[3],
        );
        // Sizes of the VM-side tables beside the heap: a table that grows with work done
        // rather than with live data is retention.
        let mut kinds: std::collections::BTreeMap<&'static str, usize> = Default::default();
        self.heap
            .for_each_live_cell(|cell| *kinds.entry(cell.profile_variant_name()).or_default() += 1);
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        eprintln!(
            "{{\"kind\":\"quench-live-cells\",\"top\":{:?}}}",
            &kinds[..kinds.len().min(8)]
        );
        let promise = &self.realm.promise;
        eprintln!(
            "{{\"kind\":\"quench-vm-tables\",\"live_slots\":{},\"reaction_capabilities\":{},\"jobs\":{},\"descriptors\":{},\"function_values\":{},\"frames\":{},\"active_call_roots\":{}}}",
            self.heap.live_slots(),
            promise.reaction_capabilities.len(),
            self.realm.jobs.len(),
            self.descriptors.len(),
            self.function_values.len(),
            self.frames.len(),
            self.active_call_roots.len(),
        );
    }

    #[cfg(feature = "profile-memory")]
    pub(crate) fn report_memory_if_enabled(&self, phase: &str) {
        if crate::trace::Channel::Memory.on() {
            self.report_memory(phase);
        }
    }

    /// `QUENCH_TRACE=function-use`: how many compiled functions have been called (their call plan is
    /// derived on first call), and the record and code bytes of those never called.
    #[cfg(feature = "profile-memory")]
    pub(crate) fn report_function_use(&self) {
        let (mut functions, mut called, mut uncalled_bytes) = (0usize, 0usize, 0usize);
        for program in self.programs.residuals() {
            for function in program
                .functions
                .iter()
                .filter_map(crate::bytecode::FunctionSlot::record)
            {
                functions += 1;
                if function.call_plan.get().is_some() {
                    called += 1;
                } else {
                    uncalled_bytes += size_of::<crate::bytecode::Function>()
                        + function.code.capacity() * size_of::<crate::bytecode::Instr>()
                        + function.wide.capacity() * size_of::<crate::bytecode::WideInstruction>();
                }
            }
        }
        eprintln!(
            "{{\"kind\":\"quench-function-use\",\"functions\":{functions},\"called\":{called},\"uncalled_record_and_code_bytes\":{uncalled_bytes}}}"
        );
    }

    #[cfg(feature = "profile-memory")]
    pub(super) fn report_memory(&self, phase: &str) {
        let (
            slots,
            slot_bytes,
            free_bytes,
            cell_bytes,
            property_values,
            property_capacity,
            property_free,
        ) = self.heap.memory_stats();
        let shape_bytes = self.shapes.capacity() * size_of::<Shape>();
        let shape_lookup_index_payload_bytes = self
            .shapes
            .iter()
            .filter_map(|shape| shape.lookup_index.get())
            .map(|index| index.payload_capacity_bytes())
            .sum::<usize>();
        let max_shape_width = self
            .shapes
            .iter()
            .map(|shape| shape.storage_len())
            .max()
            .unwrap_or(0);
        let cell_counts = self.heap.cell_counts();
        let live_payload_bytes = self.heap.live_payload_bytes();
        let (live_property_values, live_property_capacity) = self.heap.live_property_stats();
        let (
            inline_property_values,
            narrowable_inline_property_values,
            out_of_line_property_values,
            narrowable_out_of_line_property_values,
        ) = self.heap.live_property_narrow_stats();
        let (array_elements, array_capacity) = self.heap.array_element_stats();
        let (dense_array_values, narrowable_dense_array_values) =
            self.heap.dense_array_element_narrow_stats();
        let megamorphic_field_entries: usize =
            self.megamorphic_fields.iter().map(FieldCacheSet::len).sum();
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
        let mut field_add_cache_entries = 0usize;
        let mut field_add_cache_depth_counts = [0usize; FIELD_ADD_CACHE_MAX_PROTO_DEPTH + 1];
        for set in &self.field_add_sets {
            for cache in set.entries() {
                field_add_cache_entries += 1;
                field_add_cache_depth_counts[usize::from(cache.prototype_depth)] += 1;
            }
        }
        let mut field_add_set_occupancy = [0usize; FIELD_ADD_CACHE_WAYS + 1];
        for set in &self.field_add_sets {
            field_add_set_occupancy[usize::from(set.len)] += 1;
        }
        let frame_bytes: usize = self
            .frames
            .iter()
            .chain(&self.frame_pool)
            .map(|frame| {
                frame.locals.capacity() * size_of::<Value>()
                    + frame.registers.capacity() * size_of::<Value>()
            })
            .sum();
        let field_add_cache_bytes = self.field_add_indices.capacity_bytes()
            + self.field_add_sets.capacity() * size_of::<FieldAddCacheSet>()
            + self.field_add_chains.bytes();
        eprintln!(
            "{{\"kind\":\"quench-memory\",\"phase\":\"{phase}\",\"heap_slots\":{slots},\"slot_bytes\":{slot_bytes},\"free_bytes\":{free_bytes},\"cell_bytes\":{cell_bytes},\"cell_counts\":{cell_counts:?},\"property_values\":{property_values},\"property_capacity\":{property_capacity},\"property_free_ranges\":{property_free},\"live_property_values\":{live_property_values},\"live_property_capacity\":{live_property_capacity},\"inline_property_values\":{inline_property_values},\"narrowable_inline_property_values\":{narrowable_inline_property_values},\"out_of_line_property_values\":{out_of_line_property_values},\"narrowable_out_of_line_property_values\":{narrowable_out_of_line_property_values},\"array_elements\":{array_elements},\"array_capacity\":{array_capacity},\"dense_array_values\":{dense_array_values},\"narrowable_dense_array_values\":{narrowable_dense_array_values},\"shapes\":{},\"shape_capacity\":{},\"max_shape_width\":{max_shape_width},\"shape_bytes\":{shape_bytes},\"shape_lookup_index_payload_bytes\":{shape_lookup_index_payload_bytes},\"transitions\":{},\"transition_bytes\":{},\"frame_bytes\":{frame_bytes},\"field_cache_bytes\":{},\"field_cache_sites\":{},\"field_cache_site_capacity\":{},\"active_field_caches\":{active_field_caches},\"megamorphic_field_sites\":{},\"megamorphic_field_entries\":{megamorphic_field_entries},\"max_megamorphic_field_entries\":{max_megamorphic_field_entries},\"field_cache_data_bytes\":{},\"megamorphic_field_index_bytes\":{},\"field_add_index_bytes\":{},\"field_add_set_bytes\":{},\"field_add_sets\":{},\"field_add_cache_entries\":{field_add_cache_entries},\"field_add_cache_depth_counts\":{field_add_cache_depth_counts:?},\"field_add_set_occupancy\":{field_add_set_occupancy:?},\"method_cache_bytes\":{},\"megamorphic_method_sites\":{}}}",
            self.shapes.len(),
            self.shapes.capacity(),
            self.transitions.len(),
            self.transitions.bytes(),
            self.field_caches.capacity_bytes()
                + self.megamorphic_field_indices.capacity_bytes()
                + field_add_cache_bytes,
            self.field_caches.len(),
            self.field_caches.capacity(),
            self.megamorphic_fields.len(),
            self.field_caches.capacity_bytes(),
            self.megamorphic_field_indices.capacity_bytes(),
            self.field_add_indices.capacity_bytes(),
            self.field_add_sets.capacity() * size_of::<FieldAddCacheSet>(),
            self.field_add_sets.len(),
            self.method_caches.capacity_bytes(),
            self.megamorphic_methods.len(),
        );
        self.heap
            .memory_profile()
            .report(phase, cell_counts, live_payload_bytes, &self.heap);
        self.report_memory_snapshot(phase);
    }

    #[cfg(feature = "profile-memory")]
    pub(crate) fn report_memory_snapshot(&self, phase: &str) {
        self.heap.report_record_pages(phase);
        let heap = self.heap.memory_composition();
        let page_size = switches::memory_page_size();
        let (
            complete_slot_slabs,
            fully_free_slot_slabs,
            partial_slot_slabs,
            fully_empty_slot_pages,
        ) = self.heap.slot_slab_census(page_size);
        let fully_empty_slot_pages =
            fully_empty_slot_pages.map_or_else(|| "null".to_string(), |count| count.to_string());
        let shape_table_bytes = self.shapes.capacity() * size_of::<Shape>();
        let shape_lookup_bytes = self
            .shapes
            .iter()
            .filter_map(|shape| shape.lookup_index.get())
            .map(|index| index.payload_capacity_bytes())
            .sum::<usize>();
        let transition_table_bytes = self.transitions.bytes();
        let descriptor_side_table_bytes = self.descriptors.capacity()
            * size_of::<((Value, property_key::PropertyKey), PropertyAttributes)>();
        let cache_side_table_bytes = self.field_caches.capacity_bytes()
            + self.megamorphic_field_indices.capacity_bytes()
            + self.field_add_indices.capacity_bytes()
            + self.field_add_sets.capacity() * size_of::<FieldAddCacheSet>()
            + self.method_caches.capacity_bytes();
        let atom_side_table_bytes = self.atoms.capacity() * (size_of::<Atom>() + 1)
            + self.atom_sequence.appended_record_bytes()
            + (0..self.atom_sequence.appended_len())
                .map(|offset| self.atom_sequence.appended(offset).capacity())
                .sum::<usize>();
        let frame_bytes = self
            .frames
            .iter()
            .chain(&self.frame_pool)
            .map(|frame| {
                frame.locals.capacity() * size_of::<Value>()
                    + frame.registers.capacity() * size_of::<Value>()
                    + frame.original_arguments.capacity() * size_of::<Value>()
            })
            .sum::<usize>();
        let property_arena_bytes =
            heap.property_arena_values_bytes + heap.property_arena_metadata_bytes;
        let vm_metadata_bytes = shape_table_bytes
            + shape_lookup_bytes
            + transition_table_bytes
            + descriptor_side_table_bytes
            + cache_side_table_bytes
            + atom_side_table_bytes
            + frame_bytes;
        let v128_record_reserved_bytes = heap.v128_record_reserved_bytes;
        let v128_record_used_bytes = heap.v128_record_used_bytes;
        eprintln!(
            "{{\"kind\":\"quench-environment-storage\",\"phase\":\"{phase}\",\"collection\":{},\"logical_slots\":{},\"storage_bytes\":{},\"sparse_count\":{}}}",
            self.heap.collection_count(),
            heap.environment_logical_slots,
            heap.environment_storage_bytes,
            heap.environment_sparse_count,
        );
        let accounted_runtime_bytes = heap.slot_arena_reserved_bytes
            + heap.object_record_reserved_bytes
            + heap.array_record_reserved_bytes
            + heap.function_record_reserved_bytes
            + heap.promise_record_reserved_bytes
            + heap.await_record_reserved_bytes
            + heap.iterator_record_reserved_bytes
            + heap.string_record_reserved_bytes
            + v128_record_reserved_bytes
            + heap.legacy_cell_record_reserved_bytes
            + heap.free_slot_metadata_bytes
            + property_arena_bytes
            + heap.cell_payload_bytes
            + heap.array_buffer_store_bytes
            + heap.boxed_object_header_bytes
            + heap.sparse_array_sidecar_bytes
            + vm_metadata_bytes;
        eprintln!(
            "{{\"kind\":\"quench-memory-composition\",\"phase\":\"{phase}\",\"collection\":{},\"cell_kind_names\":{:?},\"cell_counts\":{:?},\"cell_variant_names\":{:?},\"cell_variant_counts\":{:?},\"occupied_slots\":{},\"complete_slot_slabs\":{},\"fully_free_slot_slabs\":{},\"partial_slot_slabs\":{},\"fully_empty_slot_pages\":{fully_empty_slot_pages},\"slot_arena_reserved_bytes\":{},\"object_record_reserved_bytes\":{},\"object_record_reusable_ids\":{},\"object_record_allocation_scan_cursor\":{},\"array_record_reserved_bytes\":{},\"array_record_reusable_ids\":{},\"array_record_allocation_scan_cursor\":{},\"function_record_reserved_bytes\":{},\"promise_record_reserved_bytes\":{},\"await_record_reserved_bytes\":{},\"iterator_record_reserved_bytes\":{},\"string_record_reserved_bytes\":{},\"v128_record_reserved_bytes\":{v128_record_reserved_bytes},\"v128_record_used_bytes\":{v128_record_used_bytes},\"legacy_cell_record_reserved_bytes\":{},\"free_slot_metadata_bytes\":{},\"object_headers\":{},\"embedded_object_headers\":{},\"boxed_object_headers\":{},\"boxed_object_header_bytes\":{},\"object_property_counts_by_width\":{:?},\"inline_property_attribution_bytes_overlapping_slots\":{},\"object_header_size_bytes\":{},\"cell_size_bytes\":{},\"slot_size_bytes\":{},\"property_arena_values_bytes\":{},\"property_arena_metadata_bytes\":{},\"property_arena_used_values\":{},\"property_arena_capacity_values\":{},\"live_property_used_values\":{},\"live_property_capacity_values\":{},\"live_property_used_values_by_width\":{:?},\"live_property_capacity_values_by_width\":{:?},\"dense_array_elements_bytes\":{},\"dense_array_headers_bytes\":{},\"dense_array_backing_count\":{},\"sparse_array_sidecar_bytes\":{},\"string_buffers_bytes\":{},\"string_buffer_count\":{},\"other_cell_payload_bytes\":{},\"cell_payload_total_bytes\":{},\"shape_table_bytes\":{},\"shape_count\":{},\"dictionary_shape_count\":{},\"shape_lookup_bytes\":{},\"transition_table_bytes\":{},\"descriptor_side_table_bytes\":{},\"cache_side_table_bytes\":{},\"atom_side_table_bytes\":{},\"frame_bytes\":{},\"profile_instrumentation_bytes\":{},\"accounted_runtime_bytes\":{},\"accounted_with_profile_bytes\":{}}}",
            self.heap.collection_count(),
            CellKind::NAMES,
            heap.cell_counts,
            heap.cell_variant_names,
            heap.cell_variant_counts,
            heap.occupied_slots,
            complete_slot_slabs,
            fully_free_slot_slabs,
            partial_slot_slabs,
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
            heap.dense_array_elements_bytes,
            heap.dense_array_headers_bytes,
            heap.dense_array_backing_count,
            heap.sparse_array_sidecar_bytes,
            heap.string_buffers_bytes,
            heap.string_buffer_count,
            heap.other_cell_payload_bytes,
            heap.cell_payload_bytes,
            shape_table_bytes,
            self.shapes.len(),
            self.shapes
                .iter()
                .filter(|shape| shape.is_dictionary())
                .count(),
            shape_lookup_bytes,
            transition_table_bytes,
            descriptor_side_table_bytes,
            cache_side_table_bytes,
            atom_side_table_bytes,
            frame_bytes,
            heap.profile_instrumentation_bytes,
            accounted_runtime_bytes,
            accounted_runtime_bytes + heap.profile_instrumentation_bytes,
        );
        crate::report_allocator_memory(phase);
    }
}
