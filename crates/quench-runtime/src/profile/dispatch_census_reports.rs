//! Execution profiling: dispatch reports.

use super::*;

#[cfg(feature = "profile-aggregate")]
#[path = "dispatch_census_reports/counters.rs"]
mod counters;
#[cfg(feature = "profile-aggregate")]
#[path = "dispatch_census_reports/rankings.rs"]
mod rankings;

impl Profile {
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
        let path = "Quench.trace";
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
#[cfg(feature = "profile-aggregate")]
fn eprint_opcode_counts<T: std::fmt::Display>(opcodes: &[T]) {
    for (index, count) in opcodes.iter().enumerate() {
        if index != 0 {
            eprint!(",");
        }
        eprint!("\"{}\":{}", crate::bytecode::Op::NAMES[index], count);
    }
}

