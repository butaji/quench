//! Execution profiling: dispatch census reports.

use super::*;

impl Profile {
    #[cfg(feature = "profile-aggregate")]
    pub fn report_dispatch_census_if_enabled(&self, program: u32) -> bool {
        if !crate::trace::Channel::Census.on() {
            return false;
        }
        // `all` sums the dispatches of every program, whose code a benchmark harness loads
        // apart from the main program.
        if crate::trace::Channel::Census.value() == Some("all") {
            let mut counts = vec![0u64; crate::bytecode::Op::COUNT];
            for program in &self.dispatched_opcodes {
                for (count, dispatched) in counts.iter_mut().zip(program) {
                    *count += dispatched;
                }
            }
            eprint!("{{\"kind\":\"quench-dispatch-opcode-census-all\",\"counts\":{{");
            for (opcode, count) in counts.iter().enumerate() {
                let separator = if opcode == 0 { "" } else { "," };
                eprint!(
                    "{separator}\"{}\":{count}",
                    crate::bytecode::Op::NAMES[opcode]
                );
            }
            eprintln!("}}}}");
            return true;
        }
        let dispatched = self
            .dispatched_opcodes
            .get(program as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let sites = self
            .site_counts
            .get(program as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let total = dispatched.iter().sum::<u64>();
        let site_total = sites.iter().flatten().sum::<u64>();
        assert_eq!(total, site_total, "dispatch opcode/site counters diverged");
        eprint!(
            "{{\"kind\":\"quench-dispatch-opcode-census\",\"total\":{total},\"site_total\":{site_total},\"binary_value_paths\":{{\"operator_order\":\"oxc_ast::ast::BinaryOperator discriminant\",\"value_tag_order\":{:?},\"path_order\":{:?},\"counts\":{:?}}},\"counts\":{{",
            crate::value::ProfileKind::NAMES,
            BinaryValuePath::NAMES,
            self.binary_value_paths,
        );
        for opcode in 0..crate::bytecode::Op::COUNT {
            if opcode != 0 {
                eprint!(",");
            }
            eprint!(
                "\"{}\":{}",
                crate::bytecode::Op::NAMES[opcode],
                dispatched.get(opcode).copied().unwrap_or(0)
            );
        }
        eprintln!("}}}}");
        true
    }

    #[cfg(feature = "profile-aggregate")]
    pub fn object_literal_instruction(
        &mut self,
        program_id: u32,
        function_id: u32,
        pc: usize,
        opcode: crate::bytecode::Op,
    ) {
        if !opcode.traits().has(crate::bytecode::Traits::OBJECT_LITERAL) {
            return;
        }
        *self
            .object_literal_site_counts
            .entry((program_id, function_id, pc))
            .or_default() += 1;
        *self
            .object_literal_dispatch_counts
            .entry((program_id, opcode as usize))
            .or_default() += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: dispatches per opcode by filtering the object literal trait to report counts by hand.
    // Delete by: a row kind query on the staged rows replaces the trait filter, so this profile dispatch can be deleted.
    pub(super) fn report_object_literal_sites_for_program(
        &self,
        program_id: u32,
        program: &crate::bytecode::ResidualProgram,
    ) {
        eprint!(
            "{{\"kind\":\"quench-object-literal-sites\",\"program_id\":{program_id},\"dispatch_counts\":{{"
        );
        // The catalog's object-literal opcodes, in catalog order (`Traits::OBJECT_LITERAL`).
        let object_literal_ops = (0..crate::bytecode::Op::COUNT)
            .filter_map(crate::bytecode::Op::from_index)
            .filter(|opcode| opcode.traits().has(crate::bytecode::Traits::OBJECT_LITERAL));
        for (index, opcode) in object_literal_ops.enumerate() {
            if index > 0 {
                eprint!(",");
            }
            let count = self
                .object_literal_dispatch_counts
                .get(&(program_id, opcode as usize))
                .copied()
                .unwrap_or_default();
            eprint!(
                "\"{}\":{count}",
                crate::bytecode::Op::NAMES[opcode as usize]
            );
        }
        eprint!("}},\"sites\":[");
        for (index, site) in object_literal_site_executions(self, program_id, program)
            .iter()
            .enumerate()
        {
            if index > 0 {
                eprint!(",");
            }
            eprint!(
                "{{\"function\":{},\"pc\":{},\"dispatch_op\":\"{}\",\"site_op\":\"{}\",\"site\":{},\"key_count\":{},\"executions\":{}}}",
                site.function,
                site.pc,
                crate::bytecode::Op::NAMES[site.dispatch_op as usize],
                crate::bytecode::Op::NAMES[site.site_op as usize],
                site.site,
                site.key_count,
                site.executions,
            );
        }
        eprintln!("]}}");
    }

    #[cfg(feature = "profile-aggregate")]
    pub fn report_object_literal_sites(
        &self,
        program_id: u32,
        program: &crate::bytecode::ResidualProgram,
    ) {
        self.report_object_literal_sites_for_program(program_id, program);
    }

    #[cfg(feature = "profile-aggregate")]
    pub fn report(
        &mut self,
        heap: &crate::heap::Heap,
        program_id: u32,
        program: &crate::bytecode::ResidualProgram,
    ) {
        // A program releases bytecode records after compiling them. The full
        // function/site report needs those records, but physical opcode and
        // pair counters remain available and can still be reported safely.
        if program
            .functions
            .iter()
            .any(|function| function.record().is_none())
        {
            self.report_released_program(program_id);
            return;
        }
        let heap_stats = heap.stats();
        let gc = heap.gc_profile();
        self.allocations = heap_stats.0;
        self.collections = heap_stats.1;
        self.peak_live = heap_stats.2 as u64;
        self.peak_survivors = heap_stats.3 as u64;
        self.max_gc_threshold = heap_stats.4 as u64;
        let mut pairs: Vec<_> = self
            .pairs
            .get(program_id as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, n)| *n > 0)
            .collect();
        pairs.sort_unstable_by_key(|(_, n)| std::cmp::Reverse(*n));
        let mut pair_sites: Vec<_> = self
            .pair_sites
            .iter()
            .filter(|((site_program, _, _), _)| *site_program == program_id)
            .collect();
        pair_sites.sort_unstable_by_key(|(_, count)| std::cmp::Reverse(**count));
        let mut triple_sites: Vec<_> = self
            .triple_sites
            .iter()
            .filter(|((site_program, _, _), _)| *site_program == program_id)
            .collect();
        triple_sites.sort_unstable_by_key(|(_, count)| std::cmp::Reverse(**count));
        let mut binary_modes: Vec<_> = self
            .binary_operand_modes
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, count)| *count != 0)
            .collect();
        binary_modes.sort_unstable_by_key(|(_, count)| std::cmp::Reverse(*count));
        let numeric_dispatches = program
            .functions
            .iter()
            .filter_map(crate::bytecode::FunctionSlot::record)
            .filter(|function| function.dispatch == crate::bytecode::DispatchClass::Numeric)
            .count();
        let binary_dependencies = dependencies::binary_pairs(&self.pair_sites, program_id, program);
        regional::report(self, program_id, program);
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
            heap_stats.1,
            gc.mark_nanos,
            gc.sweep_nanos,
            gc.mark_clear_nanos,
            gc.allocations_between_collections_total,
            gc.allocations_between_collections_min,
            gc.allocations_between_collections_max,
            gc.survivors_total,
            gc.survivors_min,
            gc.survivors_max,
            gc.sweep_slots,
        );
        eprint!(
            "{{\"kind\":\"quench-profile\",\"allocations\":{},\"allocation_kinds\":{{\"names\":[\"object\",\"array\",\"map\",\"set\",\"iterator\",\"weak_map\",\"weak_set\",\"weak_ref\",\"function\",\"environment\",\"string\",\"bigint\",\"symbol\",\"date\",\"error\"],\"size_buckets\":[0,7,15,31,63,127,255,null],\"counts\":{:?},\"payload_bytes\":{:?},\"bucket_counts\":{:?}}},\"collections\":{},\"peak_live\":{},\"peak_survivors\":{},\"max_gc_threshold\":{},\"gc\":{{\"roots\":{},\"work_items\":{},\"max_worklist\":{},\"marked\":{},\"freed\":{},\"sweep_slots\":{},\"mark_nanos\":{},\"sweep_nanos\":{},\"marked_kinds\":{:?}}},\"shape_transitions\":{{\"hits\":{},\"misses\":{}}},\"dictionary_transitions\":{{\"names\":[\"property_count\",\"deletion_pattern\",\"prototype_use\",\"module_namespace\"],\"counts\":{:?}}},\"field_cache\":{{\"hits\":{},\"misses\":{},\"tiers\":{:?},\"depths\":{:?}}},\"method_cache\":{{\"hits\":{},\"misses\":{},\"tiers\":{:?},\"refill_names\":[\"first\",\"post_gc\",\"post_mutation\"],\"refills\":{:?},\"same_target_names\":[\"gc\",\"mutation\"],\"same_targets\":{:?},\"invalidation_names\":[\"gc_candidates\",\"mutation_cleared\"],\"invalidation_entries\":{:?},\"dead_after_gc\":{}}},\"dynamic_atoms\":{},\"dynamic_strings\":{{\"hits\":{},\"misses\":{}}},\"string_concats\":{{\"coercing\":{},\"both_strings\":{},\"cache_hits\":{},\"cache_misses\":{},\"size_buckets\":{:?},\"max_bytes\":{},\"operand_shape_names\":[\"inline_flat\",\"shared_flat\",\"rope\"],\"operand_shapes\":{:?},\"result_shape_names\":[\"flat\",\"rope\"],\"result_shapes\":{:?}}},\"operand_tags\":{:?},\"binary_ops\":{:?},\"numeric_binary_paths\":{{\"names\":[\"fast_hit\",\"integer_operator_miss\",\"type_miss\"],\"counts\":{:?}}},\"branch_values\":{{\"names\":[\"undefined\",\"null\",\"boolean\",\"integer\",\"double\",\"heap\"],\"outcome_names\":[\"falsey\",\"truthy\"],\"counts\":{:?}}},\"method_argc\":{:?},\"calls\":{{\"source_names\":[\"dynamic\",\"known\",\"method\",\"this_method\",\"construct\"],\"sources\":{:?},\"target_names\":[\"native\",\"user\",\"numeric_user\"],\"targets\":{:?},\"target_argc\":{:?}}},\"terminal_calls\":{:?},\"indexed_access\":{{\"get_names\":[\"int_dense\",\"int_sparse\",\"int_missing\",\"wide_dense\",\"wide_sparse\",\"wide_missing\",\"numeric_non_array\",\"property\"],\"gets\":{:?},\"set_names\":[\"int_replace\",\"int_grow\",\"int_sparse\",\"wide_replace\",\"wide_grow\",\"wide_sparse\",\"numeric_non_array\",\"property\"],\"sets\":{:?},\"dispatch_names\":[\"get_general\",\"get_numeric\",\"set_general\",\"set_numeric\"],\"dispatches\":{:?}}},\"array_writes\":{{\"names\":[\"unique\",\"shared\"],\"counts\":{:?}}},\"dispatch_classes\":[{},{}],\"opcodes\":{{",
            self.allocations,
            gc.allocated_kinds,
            gc.allocated_payload_bytes,
            gc.allocated_size_buckets,
            self.collections,
            self.peak_live,
            self.peak_survivors,
            self.max_gc_threshold,
            gc.roots,
            gc.work_items,
            gc.max_worklist,
            gc.marked,
            gc.freed,
            gc.sweep_slots,
            gc.mark_nanos,
            gc.sweep_nanos,
            gc.marked_kinds,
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
        for (index, count) in opcodes.iter().enumerate() {
            if index != 0 {
                eprint!(",");
            }
            eprint!("\"{}\":{}", crate::bytecode::Op::NAMES[index], count);
        }
        eprint!("}}");
        dispatch_opcodes::report(self, program_id, program);
        dispatch_pairs::report(self, program_id, program);
        eprint!(
            ",\"binary_pair_dependencies\":{{\"names\":[\"none\",\"left\",\"right\",\"both\"],\"counts\":{:?}}},\"top_pairs\":[",
            binary_dependencies
        );
        for (position, (id, count)) in pairs.iter().take(20).enumerate() {
            if position != 0 {
                eprint!(",");
            }
            eprint!(
                "[\"{}\",\"{}\",{}]",
                crate::bytecode::Op::NAMES[id / crate::bytecode::Op::COUNT],
                crate::bytecode::Op::NAMES[id % crate::bytecode::Op::COUNT],
                count
            );
        }
        eprint!("],\"binary_operand_modes\":[");
        for (position, (mode, count)) in binary_modes.iter().enumerate() {
            if position != 0 {
                eprint!(",");
            }
            eprint!("[{}, {}, {}, {}]", mode / 16, mode / 4 % 4, mode % 4, count);
        }
        eprint!("],\"top_pair_sites\":[");
        for (position, ((_, function, pc), count)) in pair_sites.iter().take(20).enumerate() {
            if position != 0 {
                eprint!(",");
            }
            let code = &program.function(*function as usize).code;
            eprint!(
                "{{\"function\":{},\"pc\":{},\"first\":\"{}\",\"second\":\"{}\",\"count\":{}}}",
                function,
                pc,
                crate::bytecode::Op::NAMES[code[*pc as usize].op() as usize],
                crate::bytecode::Op::NAMES[code[*pc as usize + 1].op() as usize],
                count
            );
        }
        eprint!("],\"top_triple_sites\":[");
        for (position, ((_, function, pc), count)) in triple_sites.iter().take(40).enumerate() {
            if position != 0 {
                eprint!(",");
            }
            let code = &program.function(*function as usize).code;
            eprint!(
                "{{\"function\":{},\"pc\":{},\"first\":\"{}\",\"second\":\"{}\",\"third\":\"{}\",\"count\":{}}}",
                function,
                pc,
                crate::bytecode::Op::NAMES[code[*pc as usize].op() as usize],
                crate::bytecode::Op::NAMES[code[*pc as usize + 1].op() as usize],
                crate::bytecode::Op::NAMES[code[*pc as usize + 2].op() as usize],
                count
            );
        }
        eprint!("]");
        instruction_words::report(program);
        root_maps::report(self, program_id, program);
        regional::report_functions(self, program_id, program);
        #[cfg(feature = "profile-trace")]
        {
            let path = crate::trace::Channel::ProfileTrace
                .value()
                .unwrap_or("Quench.trace");
            let mut data = b"P1TR\x01\0\0\0".to_vec();
            data.extend_from_slice(&self.trace);
            if let Err(error) = std::fs::write(path, data) {
                eprintln!("Quench: cannot write trace: {error}");
            }
        }
    }

    #[cfg(feature = "profile-aggregate")]
    pub(super) fn report_released_program(&self, program_id: u32) {
        let opcodes = self
            .dispatched_opcodes
            .get(program_id as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let pairs = self
            .pairs
            .get(program_id as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        eprint!(
            "{{\"kind\":\"quench-profile-released-program\",\"program_id\":{program_id},\"opcodes\":{{"
        );
        eprint_opcode_counts(opcodes);
        eprint!("}},\"pairs\":[");
        let mut first = true;
        for (index, count) in pairs
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, count)| *count != 0)
        {
            if !first {
                eprint!(",");
            }
            first = false;
            eprint!(
                "[\"{}\",\"{}\",{}]",
                crate::bytecode::Op::NAMES[index / crate::bytecode::Op::COUNT],
                crate::bytecode::Op::NAMES[index % crate::bytecode::Op::COUNT],
                count,
            );
        }
        eprintln!("]}}");
    }

    #[cfg(not(feature = "profile-aggregate"))]
    pub fn report(&mut self, _: &crate::heap::Heap, _: u32, _: &crate::bytecode::ResidualProgram) {}
}

/// Prints the `"name":count` members of one released program's opcode counts.
fn eprint_opcode_counts<T: std::fmt::Display>(opcodes: &[T]) {
    for (index, count) in opcodes.iter().enumerate() {
        if index != 0 {
            eprint!(",");
        }
        eprint!("\"{}\":{}", crate::bytecode::Op::NAMES[index], count);
    }
}
