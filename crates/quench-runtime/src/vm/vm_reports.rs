//! Diagnostic reports of a finished or running VM: the profile-gated and execution-end reports.

#[cfg(feature = "profile-memory")]
mod memory;

#[cfg(feature = "profile-aggregate")]
use super::vm_constants::REPORTED_DISPATCH_ROWS;
use super::*;

impl Vm {
    /// Diagnostic: general-loop dispatches by the register width of their function, since
    /// register liveness (and with it promotion and move coalescing) covers only functions
    /// whose registers fit a root mask.
    #[cfg(feature = "profile-aggregate")]
    pub(super) fn report_dispatch_by_register_width(&self) {
        let mut rows = self.dispatch_rows();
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

    /// The dispatch count, registers, local atoms, program and function of every function
    /// that dispatched.
    #[cfg(feature = "profile-aggregate")]
    fn dispatch_rows(&self) -> Vec<(u64, u16, usize, usize, usize)> {
        let mut rows = Vec::new();
        for (program, functions) in self.core.profile.site_counts.iter().enumerate() {
            let Some(residual) = self
                .program_state
                .programs
                .residual(ProgramId::from_raw(program as u32))
            else {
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
        rows
    }

    pub(super) fn report_execution(&mut self, program: &ResidualProgram) {
        self.report_bytecode();
        self.report_lane_plan();
        #[cfg(feature = "profile-field-primitives")]
        self.core.profile.field_primitives.report();
        #[cfg(feature = "profile-memory")]
        self.atom_state.name_atom_memo.report_queries();
        #[cfg(feature = "profile-allocator")]
        self.report_allocator_if_enabled("complete");
        #[cfg(feature = "profile-gc-time")]
        self.report_gc_time_if_enabled();
        #[cfg(feature = "profile-aggregate")]
        if crate::trace::Channel::AllPrograms.on() {
            self.report_all_programs();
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
            self.core
                .profile
                .report_object_literal_sites(ProgramId::MAIN.raw(), program);
            #[cfg(feature = "profile-memory")]
            self.report_memory_if_enabled("complete");
            return;
        }
        self.core
            .profile
            .report(&self.core.heap, ProgramId::MAIN.raw(), program);
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("complete");
    }

    /// Every program's profile, each announced by its own JSON line.
    #[cfg(feature = "profile-aggregate")]
    fn report_all_programs(&mut self) {
        for index in 0..self.program_state.programs.len() {
            let id = ProgramId::from_raw(index as u32);
            if let Some(residual) = self.program_state.programs.get(id) {
                eprintln!(
                    "{{\"kind\":\"quench-profile-program\",\"program_id\":{},\"source_name\":{:?}}}",
                    id.raw(),
                    residual.source_name,
                );
                self.core
                    .profile
                    .report(&self.core.heap, id.raw(), &residual);
            }
        }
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
        let (_, collections, _, _, _, _) = self.core.heap.stats();
        let gc = self.core.heap.gc_profile();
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
        self.report_live_cells();
        self.report_vm_tables();
    }

    /// The live cells by variant, the largest eight first.
    #[cfg(feature = "profile-gc-time")]
    fn report_live_cells(&self) {
        let mut kinds: std::collections::BTreeMap<&'static str, usize> = Default::default();
        self.core
            .heap
            .for_each_live_cell(|cell| *kinds.entry(cell.profile_variant_name()).or_default() += 1);
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        eprintln!(
            "{{\"kind\":\"quench-live-cells\",\"top\":{:?}}}",
            &kinds[..kinds.len().min(8)]
        );
    }

    /// Sizes of the VM-side tables beside the heap: a table that grows with work done
    /// rather than with live data is retention.
    #[cfg(feature = "profile-gc-time")]
    fn report_vm_tables(&self) {
        let promise = &self.core.realm.promise;
        eprintln!(
            "{{\"kind\":\"quench-vm-tables\",\"live_slots\":{},\"reaction_capabilities\":{},\"jobs\":{},\"descriptors\":{},\"function_values\":{},\"frames\":{},\"active_call_roots\":{}}}",
            self.core.heap.live_slots(),
            promise.reaction_capabilities.len(),
            self.core.realm.jobs.len(),
            self.object_tables.descriptors.len(),
            self.object_tables.function_values.len(),
            self.call_stack.frames.len(),
            self.call_stack.active_call_roots.len(),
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
        for program in self.program_state.programs.residuals() {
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
}
