//! Execution profiling: the heap, cache, call and dispatch counters of a dispatch census report.

use super::*;

impl Profile {
    /// Prints the allocation variants of the heap and the collector's breakdown.
    pub(super) fn report_allocation_and_gc(
        &self,
        heap: &crate::heap::Heap,
        gc: &crate::heap::GcProfile,
    ) {
        eprintln!(
            "{{\"kind\":\"quench-allocation-variants\",\"counts\":{{{}}}}}",
            heap.allocated_variants()
                .iter()
                .map(|(name, count)| format!("\"{name}\":{count}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        eprintln!(
            "{{\"kind\":\"quench-gc-breakdown\",\"collections\":{},\"mark_nanos\":{},\"sweep_nanos\":{},\"mark_clear_nanos\":{},\"allocations_between_collections\":{{\"total\":{},\"min\":{},\"max\":{}}},\"survivors\":{{\"total\":{},\"min\":{},\"max\":{}}},\"sweep_slots\":{}}}",
            self.collections,
            gc.mark_nanos,
            gc.sweep_nanos,
            gc.mark_clear_nanos,
            gc.aggregate.allocations_between_collections_total,
            gc.aggregate.allocations_between_collections_min,
            gc.aggregate.allocations_between_collections_max,
            gc.aggregate.survivors_total,
            gc.aggregate.survivors_min,
            gc.aggregate.survivors_max,
            gc.aggregate.sweep_slots,
        );
    }

    /// Prints the heap, collector and shape, dictionary and field counters of the profile line.
    pub(super) fn report_heap_counters(&self, gc: &crate::heap::GcProfile) {
        eprint!(
            "{{\"kind\":\"quench-profile\",\"allocations\":{},\"allocation_kinds\":{{\"names\":[\"object\",\"array\",\"map\",\"set\",\"iterator\",\"weak_map\",\"weak_set\",\"weak_ref\",\"function\",\"environment\",\"string\",\"bigint\",\"symbol\",\"date\",\"error\"],\"size_buckets\":[0,7,15,31,63,127,255,null],\"counts\":{:?},\"payload_bytes\":{:?},\"bucket_counts\":{:?}}},\"collections\":{},\"peak_live\":{},\"peak_survivors\":{},\"max_gc_threshold\":{},\"gc\":{{\"roots\":{},\"work_items\":{},\"max_worklist\":{},\"marked\":{},\"freed\":{},\"sweep_slots\":{},\"mark_nanos\":{},\"sweep_nanos\":{},\"marked_kinds\":{:?}}},",
            self.allocations,
            gc.aggregate.allocated_kinds,
            gc.aggregate.allocated_payload_bytes,
            gc.aggregate.allocated_size_buckets,
            self.collections,
            self.peak_live,
            self.peak_survivors,
            self.max_gc_threshold,
            gc.aggregate.roots,
            gc.aggregate.work_items,
            gc.aggregate.max_worklist,
            gc.aggregate.marked,
            gc.aggregate.freed,
            gc.aggregate.sweep_slots,
            gc.mark_nanos,
            gc.sweep_nanos,
            gc.aggregate.marked_kinds,
        );
    }

    /// Prints the method cache, shape transition and field cache counters of the profile line.
    pub(super) fn report_cache_counters(&self) {
        eprint!(
            "\"shape_transitions\":{{\"hits\":{},\"misses\":{}}},\"dictionary_transitions\":{{\"names\":[\"property_count\",\"deletion_pattern\",\"prototype_use\",\"module_namespace\"],\"counts\":{:?}}},\"field_cache\":{{\"hits\":{},\"misses\":{},\"tiers\":{:?},\"depths\":{:?}}},\"method_cache\":{{\"hits\":{},\"misses\":{},\"tiers\":{:?},\"refill_names\":[\"first\",\"post_gc\",\"post_mutation\"],\"refills\":{:?},\"same_target_names\":[\"gc\",\"mutation\"],\"same_targets\":{:?},\"invalidation_names\":[\"gc_candidates\",\"mutation_cleared\"],\"invalidation_entries\":{:?},\"dead_after_gc\":{}}},",
            self.shape_transition_hits,
            self.shape_transition_misses,
            self.dictionary_transitions,
            self.field_cache_hits,
            self.field_cache_misses,
            self.field_cache_tiers,
            self.field_cache_depths,
            self.method_cache_hits,
            self.method_cache_misses,
            self.method_cache_tiers,
            self.method_cache_refills,
            self.method_cache_same_targets,
            self.method_cache_cleared,
            self.method_cache_dead_after_gc,
        );
    }

    /// Prints the string, operand, binary, branch and call counters of the profile line.
    pub(super) fn report_call_counters(&self) {
        eprint!(
            "\"dynamic_atoms\":{},\"dynamic_strings\":{{\"hits\":{},\"misses\":{}}},\"string_concats\":{{\"coercing\":{},\"both_strings\":{},\"cache_hits\":{},\"cache_misses\":{},\"size_buckets\":{:?},\"max_bytes\":{},\"operand_shape_names\":[\"inline_flat\",\"shared_flat\",\"rope\"],\"operand_shapes\":{:?},\"result_shape_names\":[\"flat\",\"rope\"],\"result_shapes\":{:?}}},\"operand_tags\":{:?},\"binary_ops\":{:?},\"numeric_binary_paths\":{{\"names\":[\"fast_hit\",\"integer_operator_miss\",\"type_miss\"],\"counts\":{:?}}},\"branch_values\":{{\"names\":[\"undefined\",\"null\",\"boolean\",\"integer\",\"double\",\"heap\"],\"outcome_names\":[\"falsey\",\"truthy\"],\"counts\":{:?}}},\"method_argc\":{:?},\"calls\":{{\"source_names\":[\"dynamic\",\"known\",\"method\",\"this_method\",\"construct\"],\"sources\":{:?},\"target_names\":[\"native\",\"user\",\"numeric_user\"],\"targets\":{:?},\"target_argc\":{:?}}},\"terminal_calls\":{:?},",
            self.dynamic_atoms,
            self.dynamic_string_hits,
            self.dynamic_string_misses,
            self.string_concats[0],
            self.string_concats[1],
            self.concat_cache_hits,
            self.concat_cache_misses,
            self.concat_size_buckets,
            self.max_concat_bytes,
            self.concat_operand_shapes,
            self.concat_result_shapes,
            self.operand_tags,
            self.binary_ops,
            self.numeric_binary_paths,
            self.branch_values,
            self.method_argc,
            self.call_sources,
            self.call_targets,
            self.call_target_argc,
            self.terminal_calls,
        );
    }

    /// Prints the indexed access and array write counters, the dispatch class sizes, and the opening of `opcodes`.
    pub(super) fn report_dispatch_counters(
        &self,
        program: &crate::bytecode::ResidualProgram,
        program_id: u32,
    ) {
        let numeric_dispatches = program
            .functions
            .iter()
            .filter_map(crate::bytecode::FunctionSlot::record)
            .filter(|function| function.dispatch == crate::bytecode::DispatchClass::Numeric)
            .count();
        eprint!(
            "\"indexed_access\":{{\"get_names\":[\"int_dense\",\"int_sparse\",\"int_missing\",\"wide_dense\",\"wide_sparse\",\"wide_missing\",\"numeric_non_array\",\"property\"],\"gets\":{:?},\"set_names\":[\"int_replace\",\"int_grow\",\"int_sparse\",\"wide_replace\",\"wide_grow\",\"wide_sparse\",\"numeric_non_array\",\"property\"],\"sets\":{:?},\"dispatch_names\":[\"get_general\",\"get_numeric\",\"set_general\",\"set_numeric\"],\"dispatches\":{:?}}},\"array_writes\":{{\"names\":[\"unique\",\"shared\"],\"counts\":{:?}}},\"dispatch_classes\":[{},{}],\"opcodes\":{{",
            self.index_gets,
            self.index_sets,
            self.index_dispatches,
            self.array_write_ownership,
            program.functions.len() - numeric_dispatches,
            numeric_dispatches
        );
        let opcodes = self
            .opcodes
            .get(program_id as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        eprint_opcode_counts(opcodes);
        eprint!("}}");
    }
}
