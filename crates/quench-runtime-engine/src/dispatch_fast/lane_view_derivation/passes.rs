//! The passes of `derive_lane_view`, run in order on one [`Lane`]: the record scan's state,
//! which each pass reads and rewrites until the lane view takes it.
use super::*;

#[path = "passes/hazards.rs"]
mod hazards;
#[path = "passes/state.rs"]
mod state;
#[path = "passes/view_facts.rs"]
mod view_facts;
use hazards::{hazard, plain_served};
use quench_runtime::bitset::BitSet;
use state::{FunctionFacts, Specialized};
use view_facts::{
    fresh_prologue, has_operand_feedback_in, hinted_records, loop_backedge_index,
    loop_kernel_handles, osr_table, plain_backward_jump_count, reads_through_this,
};

/// The farthest a fused record's reach may lie before a reader of the accumulator.
const FUSED_REACH: usize = 6;

/// The state the passes of one derivation share, from the record scan on.
pub(super) struct Lane<'a, 'live> {
    facts: FunctionFacts<'a, 'live>,
    scanned: Scanned,
    spec: Specialized,
}

/// The register masks of `live`, which the lane derives on first use.
fn live_masks<'l>(
    live: &dyn Fn() -> Option<&'l std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
) -> Option<&'l quench_runtime::compile::liveness::RegisterMasks> {
    live().map(|masks| &**masks)
}

impl<'a, 'live> Lane<'a, 'live> {
    /// The record scan: one record per instruction, with the facts its passes read.
    pub(super) fn scan(
        function: &'a Function,
        constants: &'a [Value],
        live: &'a dyn Fn() -> Option<
            &'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>,
        >,
        kind: quench_runtime::bytecode::ProgramKind,
        plan: crate::compiled::admission::RecordPlan,
        proper_tail_calls: bool,
    ) -> Self {
        let facts = FunctionFacts::of(function, constants, live, kind, plan, proper_tail_calls);
        // One function-wide fact, consulted per local load; it scans the whole body.
        let kept_arguments = std::cell::OnceCell::new();
        let scanned = scan_records(facts.scan(&kept_arguments));
        Self {
            facts,
            scanned,
            spec: Specialized::default(),
        }
    }

    /// Runs of vector instructions execute as one record each (`vector_region`): placed
    /// before the fusions, which then leave each region's first record alone. Only a
    /// body with SIMD operators derives the liveness they read.
    pub(super) fn install_vector_regions(
        &mut self,
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    ) {
        let vectors = self.facts.wasm
            && self.facts.decoded.iter().any(|instruction| {
                quench_runtime::staged::wasm_simd(instruction.op())
                    || quench_runtime::staged::wasm_simd_shuffle(instruction.op())
            });
        let regions: Box<[vector_region::VectorRegion]> =
            match vectors.then(self.facts.live).flatten() {
                Some(live) => vector_region::vector_regions(
                    &self.facts.decoded,
                    self.facts.constants,
                    heap,
                    self.facts.memory_register,
                    live,
                    &self.facts.entered,
                    &self.scanned.exits,
                    &self.scanned.produced,
                ),
                None => Vec::new(),
            }
            .into_boxed_slice();
        for region in &regions {
            self.scanned.records[region.first()].set_row(vector_region::region_handler());
            self.scanned.records[region.first()].operand = LaneOperand { region };
        }
        self.spec.vector_regions = regions;
    }

    /// A Wasm table follows its selected entry's jump, so every entry must run in the lane.
    pub(super) fn wasm_branch_tables(&mut self) {
        if !self.facts.wasm {
            return;
        }
        for (pc, &instruction) in self.facts.decoded.iter().enumerate() {
            if quench_runtime::staged::wasm_branch_table(instruction.op())
                && quench_runtime::bytecode::branch_table_entries(pc, instruction)
                    .any(|entry| self.scanned.exits.contains(entry))
            {
                self.scanned.records[pc].set_row(lane_row!(exit_lane));
                self.scanned.exits.insert(pc);
                self.scanned.accumulator_registers[pc] = NO_ACCUMULATOR;
            }
        }
    }

    /// The returning, local, capture and environment-window records of the body, then its loop
    /// sites. A Wasm view's records take no JavaScript context (`script_handler!`), so it has no
    /// environment window.
    pub(super) fn specialize_sites(
        &mut self,
        function_id: u32,
        sites: &[quench_runtime::bytecode::FieldSite],
        diagnostics: (bool, &'static Tiers),
    ) {
        specialize_returning_binaries(
            &self.facts.decoded,
            self.facts.constants,
            &mut self.scanned.records,
        );
        if !self.facts.wasm {
            specialize_frame_locals(
                &self.facts.decoded,
                self.facts.function,
                &mut self.scanned.records,
            );
        }
        specialize_captures(&mut self.scanned.records);
        self.spec.environment_window = if self.facts.wasm {
            None
        } else {
            specialize_environment_window(
                self.facts.function,
                &self.facts.decoded,
                &mut self.scanned.records,
            )
        };
        (self.spec.loops, self.spec.osr_rejections) =
            self.loop_sites(function_id, sites, diagnostics);
    }

    /// The loop sites the loop tier installs in a JavaScript body, with the loops it rejects.
    fn loop_sites(
        &mut self,
        function_id: u32,
        sites: &[quench_runtime::bytecode::FieldSite],
        diagnostics: (bool, &'static Tiers),
    ) -> (
        Box<[LoopSite]>,
        Vec<(crate::compiled::RegionRejection, usize)>,
    ) {
        if !self.facts.loop_tier || self.facts.wasm {
            return Default::default();
        }
        install_loop_sites(
            function_id,
            self.facts.function,
            &self.facts.decoded,
            self.facts.constants,
            sites,
            self.facts.live,
            diagnostics,
            &mut self.scanned.records,
        )
    }

    /// The script handlers of a JavaScript body, then its loop kernels.
    pub(super) fn specialize_script_handlers(&mut self) {
        // The fused records are script handlers; Wasm bodies run none.
        if !self.facts.wasm {
            specialize_constant_returns(&mut self.scanned.records);
            specialize_script_calls(
                &mut self.scanned.records,
                self.facts.function.undefined_register,
                self.facts.admits_returns,
            );
            specialize_proved_arrays(&self.facts.decoded, &mut self.scanned.records);
        }
        // Loop kernels take their test records last, keeping each record's final handler.
        // Every mode runs them: a loop a kernel takes parks its tier site (`install_loop_sites`), since
        // the compiled tiers project the interpreter's fastest form of the loop, its kernel; the kernel
        // places the site where it stands down (`LoopKernel::stand_down`).
        self.spec.loop_kernels = if self.facts.wasm {
            Box::default()
        } else {
            let masks = live_masks(self.facts.live);
            loop_kernel::install_loop_kernels(
                &self.facts.decoded,
                self.facts.constants,
                self.facts.function,
                &self.scanned.exits,
                (&mut *self.scanned.records, &*self.spec.loops),
                masks,
                !self.facts.loop_tier,
            )
        };
    }

    /// The int32 kinds of the registers and the operator records they prove.
    pub(super) fn specialize_operators(&mut self) {
        // The int32 kinds of the registers (`int_kinds`), which pick the operator records' proven forms.
        // A loop kernel or vector region writes its untracked registers from its own code; keep
        // those registers `Tagged` so `int_kinds` coexists safely with kernels in the same body.
        let untracked =
            untracked_kernel_registers(usize::from(self.facts.function.registers), &self.spec.loop_kernels);
        self.spec.int_kinds = (!self.facts.wasm && self.spec.vector_regions.is_empty())
            .then(|| {
                int_kinds::analyze(
                    &self.facts.decoded,
                    self.facts.constants,
                    live_masks(self.facts.live),
                    usize::from(self.facts.function.registers),
                    self.facts.resolves_names,
                    self.facts.speculates,
                    !self.facts.function.handlers.is_empty(),
                    &untracked,
                )
            })
            .flatten();
    }

    /// The fusion passes, then the loop step and compare proofs. Returns the fused spans.
    pub(super) fn fuse_records(&mut self) -> Vec<(usize, usize)> {
        // Adjacent generated rows the staged pair list names run as one generated record.
        // Wasm records fuse too (a bit-field extraction then its i32 operator).
        // Records that read the accumulator wait for the pass at the end, past the
        // accumulator hazard check, which recognizes only generated rows.
        let fused = crate::jit_routes::lane_fusion().map_or_else(Vec::new, |fuse| {
            fuse(
                &mut self.scanned.records,
                &self.facts.decoded,
                self.facts.constants,
                live_masks(self.facts.live),
                self.facts.loop_tier,
                self.facts.function.handlers.is_empty(),
            )
        });
        self.spec.proven_counters = self
            .spec
            .int_kinds
            .as_ref()
            .map(|kinds| {
                int_steps::prove_loop_steps(
                    &self.facts.decoded,
                    self.facts.constants,
                    &mut self.scanned.records,
                    kinds,
                    &mut self.spec.int_speculating,
                )
            })
            .unwrap_or_default();
        if let Some(kinds) = self.spec.int_kinds.as_ref() {
            prove_compare_jumps(
                self.facts.constants,
                &mut self.scanned.records,
                kinds,
                &mut self.spec.int_speculating,
            );
        }
        fused
    }

    /// A record reads the accumulator its predecessor produced only when control reaches it
    /// from that predecessor running its own handler. A fusion replaces a record's handler, or
    /// runs records ahead of it and lands past them, without carrying what the replaced or
    /// skipped producers wrote (a fused postfix update skips its `IncDec` row), so a plain
    /// accumulator reader within reach of a changed record reads its operand from the register.
    /// A fused record that ends at the reader's predecessor publishes that predecessor's carry-out
    /// (its last link's `Carried`, `fused_rows`, `chain_rows`), so it does not count as a change
    /// there, as long as the link publishes the register the reader takes. A change that reports no
    /// span (`fuse_target_backedges`) counts as one.
    pub(super) fn fall_back_hazards(&mut self, fused: Vec<(usize, usize)>) {
        if self.facts.wasm {
            return;
        }
        let changed = self.changed_records();
        let mut fused_last: Vec<Option<usize>> = vec![None; self.scanned.records.len()];
        for (head, last) in fused {
            fused_last[head] = Some(last);
        }
        for pc in 1..self.scanned.records.len() {
            if !self.reaches_hazard(&changed, &fused_last, pc) {
                continue;
            }
            let op = self.facts.decoded[pc].op() as u16;
            let Some((backward, _)) = plain_served(
                self.scanned.records[pc].kind(),
                op,
                &[ACC_A, ACC_B, ACC_C, ACC_PAIR],
            ) else {
                continue;
            };
            if let Some(plain) = handler_in_lane(backward, ACC_NONE, usize::from(op)) {
                self.scanned.records[pc].set_row(plain.handler);
            }
        }
    }

    /// The records whose handler differs from the one the scan selected.
    fn changed_records(&self) -> BitSet {
        let records = &self.scanned.records;
        BitSet::from_fn(records.len(), |pc| {
            records[pc].kind() != self.scanned.selected[pc].kind()
        })
    }

    /// Whether a change within reach of the reader at `pc` can leave it without the carry it expects.
    fn reaches_hazard(&self, changed: &BitSet, fused_last: &[Option<usize>], pc: usize) -> bool {
        let publishes = self.scanned.produced[pc - 1].is_some()
            && lane_frame::row_produces(self.facts.decoded[pc - 1].op());
        (pc.saturating_sub(FUSED_REACH)..pc)
            .any(|head| changed.contains(head) && hazard(fused_last, head, pc, publishes))
    }

    /// The operator specializations that run last, past the fusions and the accumulator check.
    pub(super) fn specialize_tail(&mut self) {
        // Last, so the fusions above and the accumulator check see each record's generated row.
        if !self.facts.wasm {
            specialize_plain_operators(
                &self.facts.decoded,
                self.facts.constants,
                &mut self.scanned.records,
                self.spec.int_kinds.as_ref(),
                &mut self.spec.int_speculating,
            );
            specialize_register_operands(&mut self.scanned.records);
        }
    }

    /// The lane's entry bitset (a record that runs far enough and reads no accumulator) and
    /// whether the entry run returns.
    pub(super) fn run_entries(&mut self) {
        // A resumed JavaScript loop body's straight tail jumps back to its head, so its run
        // continues there; a Wasm body resumes nowhere, and following its jumps only made more
        // of its PCs entries, whose lane runs a `return_call` chain left at once (TOD-19:
        // `return_call_ref.wast` 510 -> 797 ms).
        let min_run = if closes_loop(&self.facts.decoded, &self.scanned.exits) {
            LANE_ENTRY_MIN_RUN
        } else {
            LANE_ENTRY_MIN_CALL_RUN
        };
        let runs = runs_ahead_in_lane(
            &self.facts.decoded,
            &self.scanned.exits,
            min_run,
            !self.facts.wasm,
        );
        let mut entries = vec![0u64; runs.len().div_ceil(u64::BITS as usize)];
        for (pc, (run, &register)) in runs
            .iter()
            .zip(&self.scanned.accumulator_registers)
            .enumerate()
        {
            if *run >= min_run && register == NO_ACCUMULATOR {
                entries[pc / u64::BITS as usize] |= 1 << (pc % u64::BITS as usize);
            }
        }
        self.spec.entries = entries.into_boxed_slice();
        self.spec.returns_from_entry = self.scanned.accumulator_registers.first()
            == Some(&NO_ACCUMULATOR)
            && entry_run_returns(&self.facts.decoded, &self.scanned.exits);
    }

    /// The records of the finished view, with their string filters specialized and their declared
    /// feedback seeded.
    fn finish_records(
        &mut self,
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    ) -> (
        Records,
        Box<[quench_runtime::vm::engine_types::StringCaseFilter]>,
    ) {
        let filters = string_case_filter::specialize(
            heap,
            self.facts.constants,
            &self.facts.decoded,
            &mut self.scanned.records,
        );
        let records = Records::new(
            std::mem::take(&mut self.scanned.records).into_boxed_slice(),
            has_operand_feedback_in(&self.facts.decoded),
        );
        seed_declared_feedback(self.facts.function, &records);
        (records, filters)
    }

    /// The finished lane view: the records with their string filters and feedback, and the
    /// tier and cell state every view starts with.
    pub(super) fn into_view(
        mut self,
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
        sites: &[quench_runtime::bytecode::FieldSite],
        tiers: &'static Tiers,
    ) -> LaneView {
        let (records, string_case_filters) = self.finish_records(heap);
        LaneView {
            start: std::cell::Cell::new(records.base()),
            loop_at_backedge: loop_backedge_index(&self.spec.loops),
            field_records: hinted_records(&self.facts.decoded, &self.spec.loops, false),
            name_records: hinted_records(&self.facts.decoded, &self.spec.loops, true),
            this_rows: reads_through_this(&self.facts.decoded, sites),
            activation: ActivationShape::of(self.facts.function),
            memory_register: self.facts.memory_register,
            plain_backward_jump_sites: plain_backward_jump_count(&self.facts.decoded),
            speculative_registers: self.spec.speculative_registers(),
            records,
            tiers,
            target_body: std::cell::OnceCell::new(),
            _string_case_filters: string_case_filters,
            prologue: fresh_prologue(),
            tier_direct: std::cell::Cell::new(None),
            tier: std::cell::OnceCell::new(),
            entry: crate::compiled::entry_cell::EntryCell::new(),
            accumulator_registers: self.scanned.accumulator_registers.into_boxed_slice(),
            _loop_kernels: loop_kernel_handles(self.spec.loop_kernels),
            osr_rejections: osr_table(self.spec.osr_rejections),
            int_speculating: self.spec.int_speculating.into_boxed_slice(),
            proven_counters: self.spec.proven_counters.into_boxed_slice(),
            entries: self.spec.entries,
            environment_window: self.spec.environment_window,
            returns_from_entry: self.spec.returns_from_entry,
            loops: self.spec.loops,
            vector_regions: self.spec.vector_regions,
        }
    }
}

fn untracked_kernel_registers(
    registers: usize,
    kernels: &[Box<loop_kernel::LoopKernel>],
) -> quench_runtime::bitset::BitSet {
    let mut untracked = quench_runtime::bitset::BitSet::new(registers);
    for kernel in kernels {
        let shape = &kernel.shape;
        for reg in shape
            .phis
            .iter()
            .map(|&(r, _)| r)
            .chain(shape.inductions.iter().map(|&(r, _)| r))
            .chain(shape.temps.iter().map(|&(r, _)| r))
            .chain(shape.guarded.iter().copied())
        {
            untracked.checked_insert(usize::from(reg));
        }
    }
    untracked
}
