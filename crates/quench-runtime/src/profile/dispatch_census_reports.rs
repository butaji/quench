//! Execution profiling: dispatch census reports.

use super::*;

#[cfg(feature = "profile-aggregate")]
#[path = "dispatch_census_reports/counters.rs"]
mod counters;
#[cfg(feature = "profile-aggregate")]
#[path = "dispatch_census_reports/rankings.rs"]
mod rankings;

impl Profile {
    #[cfg(feature = "profile-aggregate")]
    pub fn report_dispatch_census_if_enabled(&self, program: u32) -> bool {
        if !crate::trace::Channel::Census.on() {
            return false;
        }
        // `all` sums the dispatches of every program, whose code a benchmark harness loads
        // apart from the main program.
        if crate::trace::Channel::Census.value() == Some("all") {
            self.report_all_programs_census();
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
        eprint_dispatch_counts(dispatched);
        eprintln!("}}}}");
        true
    }

    /// Prints the dispatches of all programs summed, for the `all` census.
    #[cfg(feature = "profile-aggregate")]
    fn report_all_programs_census(&self) {
        let mut counts = vec![0u64; crate::bytecode::Op::COUNT];
        for program in &self.dispatched_opcodes {
            for (count, dispatched) in counts.iter_mut().zip(program) {
                *count += dispatched;
            }
        }
        eprint!("{{\"kind\":\"quench-dispatch-opcode-census-all\",\"counts\":{{");
        eprint_opcode_counts(&counts);
        eprintln!("}}}}");
    }

    #[cfg(feature = "profile-aggregate")]
    pub fn object_literal_instruction(
        &mut self,
        program_id: u32,
        function_id: u32,
        pc: usize,
        opcode: crate::bytecode::Op,
    ) {
        if !opcode
            .traits()
            .has(crate::bytecode::Traits::RETURNING_OBJECT_LITERAL)
        {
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
        self.report_object_literal_dispatch_counts(program_id);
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

    /// Prints the dispatch count of each object literal opcode of `program_id`, in catalog order.
    #[cfg(feature = "profile-aggregate")]
    fn report_object_literal_dispatch_counts(&self, program_id: u32) {
        // The catalog's object-literal opcodes, in catalog order (`Traits::RETURNING_OBJECT_LITERAL`).
        let object_literal_ops = (0..crate::bytecode::Op::COUNT)
            .filter_map(crate::bytecode::Op::from_index)
            .filter(|opcode| {
                opcode
                    .traits()
                    .has(crate::bytecode::Traits::RETURNING_OBJECT_LITERAL)
            });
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
        self.record_heap_stats(heap);
        let gc = heap.gc_profile();
        regional::report(self, program_id, program);
        self.report_allocation_and_gc(heap, &gc);
        self.report_heap_counters(&gc);
        self.report_cache_counters();
        self.report_call_counters();
        self.report_dispatch_counters(program, program_id);
        dispatch_opcodes::report(self, program_id, program);
        dispatch_pairs::report(self, program_id, program);
        self.report_top_pairs(program_id, program);
        self.report_top_pair_sites(program_id, program);
        self.report_top_triple_sites(program_id, program);
        instruction_words::report(program);
        root_maps::report(self, program_id, program);
        regional::report_functions(self, program_id, program);
        #[cfg(feature = "profile-trace")]
        self.write_profile_trace();
    }

    /// Records the allocation and collection totals of `heap` into the profile.
    #[cfg(feature = "profile-aggregate")]
    fn record_heap_stats(&mut self, heap: &crate::heap::Heap) {
        let heap_stats = heap.stats();
        self.allocations = heap_stats.0;
        self.collections = heap_stats.1;
        self.peak_live = heap_stats.2 as u64;
        self.peak_survivors = heap_stats.3 as u64;
        self.max_gc_threshold = heap_stats.4 as u64;
    }

    /// Writes the recorded trace bytes to the profile trace file.
    #[cfg(feature = "profile-trace")]
    fn write_profile_trace(&self) {
        let path = crate::trace::Channel::ProfileTrace
            .value()
            .unwrap_or("Quench.trace");
        let mut data = b"P1TR\x01\0\0\0".to_vec();
        data.extend_from_slice(&self.trace);
        if let Err(error) = std::fs::write(path, data) {
            eprintln!("Quench: cannot write trace: {error}");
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

/// Prints the `"name":count` members of one program's dispatched opcodes, zero for those it never dispatched.
#[cfg(feature = "profile-aggregate")]
fn eprint_dispatch_counts(dispatched: &[u64]) {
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
}
