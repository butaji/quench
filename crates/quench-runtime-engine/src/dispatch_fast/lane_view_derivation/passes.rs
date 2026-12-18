//! The passes of `derive_lane_view`, run in order on one [`Lane`]: the record scan's state,
//! which each pass reads and rewrites until the lane view takes it.
use super::*;
use crate::dispatch_fast::proof::Why;
use crate::dispatch_fast::rewrite;

#[path = "passes/allocations.rs"]
mod allocations;
#[path = "passes/hazards.rs"]
mod hazards;
#[path = "passes/state.rs"]
mod state;
#[path = "passes/view_facts.rs"]
mod view_facts;
use hazards::{Source, plain_served};
use state::{FunctionFacts, Specialized};
use view_facts::{ViewFacts, loop_backedge_index};

/// The farthest a fused record's reach may lie before a reader of the accumulator.
const FUSED_REACH: usize = 6;

/// The state the passes of one derivation share, from the record scan on.
pub(super) struct Lane<'a, 'live> {
    facts: FunctionFacts<'a, 'live>,
    scanned: Scanned,
    spec: Specialized,
    sources: Vec<Source>,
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
        typed: bool,
    ) -> Self {
        let facts = FunctionFacts::of(function, constants, live, kind, plan, proper_tail_calls, typed);
        // One function-wide fact, consulted per local load; it scans the whole body.
        let kept_arguments = quench_stack::lazy::Lazy::derived(Function::kept_arguments);
        let scanned = scan_records(facts.scan(&kept_arguments));
        let sources = if !facts.wasm && scanned.accumulator_registers.iter().any(|&r| r != NO_ACCUMULATOR) {
            scanned.records.iter().map(|r| Source::Original(r.kind())).collect()
        } else {
            Vec::new()
        };
        Self {
            sources,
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
        let Some(produced) = &self.scanned.produced else { return };
        let regions: Box<[vector_region::VectorRegion]> =
            match (self.facts.live)() {
                Some(live) => vector_region::vector_regions(
                    &self.facts.decoded,
                    self.facts.constants,
                    heap,
                    self.facts.memory_register.map(quench_runtime::bytecode::Register::raw),
                    live,
                    &self.facts.entered,
                    &self.scanned.exits,
                    produced,
                ),
                None => Vec::new(),
            }
            .into_boxed_slice();
        for region in &regions {
            rewrite::draft(
                &mut self.scanned.records[region.first()],
                vector_region::region_handler(),
                Why::INSTALL.rule(),
            );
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
                rewrite::draft(&mut self.scanned.records[pc], lane_row!(exit_lane), Why::INSTALL.rule());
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
        tiers: &'static Tiers,
        specializations: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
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
            let window = specialize_environment_window(
                self.facts.function,
                &self.facts.decoded,
                &mut self.scanned.records,
            );
            specialize_proved_arrays(
                &self.facts.decoded,
                &mut self.scanned.records,
                self.facts.typed,
            );
            window
        };
        self.spec.loops = self.loop_sites(function_id, sites, tiers, specializations);
    }

    fn native_sites(&self) -> bool {
        matches!(self.facts.plan.loops, crate::compiled::admission::LoopPlacement::NativeSites)
    }

    /// The loop sites the loop tier installs in a JavaScript body, with the loops it rejects.
    fn loop_sites(
        &mut self,
        function_id: u32,
        sites: &[quench_runtime::bytecode::FieldSite],
        tiers: &'static Tiers,
        specializations: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
    ) -> Box<[LoopSite]> {
        if !self.native_sites() {
            return Default::default();
        }
        install_loop_sites(
            function_id,
            self.facts.function,
            &self.facts.decoded,
            self.facts.constants,
            sites,
            self.facts.live,
            tiers,
            specializations,
            &mut self.scanned.records,
        )
    }

    /// The script handlers of a JavaScript body.
    pub(super) fn specialize_script_handlers(&mut self) {
        // The fused records are script handlers; Wasm bodies run none.
        if !self.facts.wasm {
            specialize_constant_returns(&mut self.scanned.records);
            specialize_void_returns(&mut self.scanned.records);
            specialize_script_calls(
                &mut self.scanned.records,
                &self.facts.decoded,
                self.facts.function.undefined_register,
                self.facts.admits_returns,
            );
        }
    }

    /// Project both results of one solve. Vector regions write their own registers.
    pub(super) fn specialize_operators(
        &mut self,
        function_id: u32,
        publish: &dyn Fn(quench_runtime::staged::lifetime::PlacementColumns),
    ) {
        if self.facts.wasm || !self.spec.vector_regions.is_empty() {
            return;
        }
        let Some((kinds, placements)) = int_kinds::analyze(
            (self.facts.function, function_id),
            (&self.facts.decoded, &self.scanned.records),
            self.facts.constants,
            || live_masks(self.facts.live),
            self.facts.resolves_names,
            !self.spec.loops.is_empty(),
            self.facts.plan.speculates,
        ) else { return };
        self.spec.int_kinds = kinds;
        publish(placements);
        if let Some(kinds) = self.spec.int_kinds.as_ref() {
            int_steps::prove_compare_jumps(
                self.facts.constants,
                &mut self.scanned.records,
                kinds,
                &mut self.spec.int_speculating,
            );
        }
    }

    /// Compose records before determining which proofs the residual rows read.
    pub(super) fn fuse_records(&mut self) -> Vec<(usize, usize)> {
        // Adjacent generated rows the staged pair list names run as one generated record.
        // Wasm records fuse too (a bit-field extraction then its i32 operator).
        // Records that read the accumulator wait for the pass at the end, past the
        // accumulator hazard check, which recognizes only generated rows.
        let native_sites = self.native_sites();
        crate::jit_routes::lane_fusion().map_or_else(Vec::new, |fuse| {
            fuse(
                &mut self.scanned.records,
                &self.facts.decoded,
                live_masks(self.facts.live),
                native_sites,
                self.facts.function.handlers.is_empty(),
            )
        })
    }

    /// A record reads the accumulator its predecessor produced only when control reaches it
    /// from that predecessor running its own handler. A fusion replaces a record's handler, or
    /// runs records ahead of it and lands past them, without carrying what the replaced or
    /// skipped producers wrote (a fused postfix update skips its `IncDec` row), so a plain
    /// accumulator reader within reach of a changed record reads its operand from the register.
    /// A fused record that ends at the reader's predecessor publishes that predecessor's carry-out
    /// (its last link's `Carried`, `fused_rows`, `chain_rows`), so it does not count as a change
    /// there, as long as the link publishes the register the reader takes.
    pub(super) fn fall_back_hazards(&mut self, fused: Vec<(usize, usize)>) {
        if self.sources.is_empty() {
            return;
        }
        for (head, last) in fused {
            let current = self.scanned.records[head].kind();
            if !matches!(self.sources[head], Source::Original(kind) if kind == current) {
                self.sources[head] = Source::Fused(last);
            }
        }
        // Walk backwards so the preceding records still have exactly their
        // post-fusion kinds when a reader inspects them.
        for pc in (1..self.scanned.records.len()).rev() {
            if self.scanned.accumulator_registers[pc] != NO_ACCUMULATOR && self.reaches_hazard(pc) {
                self.fall_back_reader(pc);
            }
        }
    }

    /// Draft the plain handler of the accumulator reader at `pc`, so it reads its operand from
    /// the register.
    fn fall_back_reader(&mut self, pc: usize) {
        let op = self.facts.decoded[pc].op() as u16;
        let Some((backward, _)) = plain_served(
            self.facts.typed,
            self.scanned.records[pc].kind(),
            op,
            &[ACC_A, ACC_B, ACC_C, ACC_PAIR],
        ) else {
            return;
        };
        if let Some(plain) = handler_in_lane(self.facts.typed, backward, ACC_NONE, usize::from(op)) {
            rewrite::draft(&mut self.scanned.records[pc], plain.handler, Why::INSTALL.rule());
        }
    }

    /// A reader exists only if the previous handler produced its register.
    fn reaches_hazard(&self, pc: usize) -> bool {
        let publishes = lane_frame::row_produces(self.facts.decoded[pc - 1].op());
        (pc.saturating_sub(FUSED_REACH)..pc).any(|head| {
            self.sources[head].hazard(self.scanned.records[head].kind(), pc, publishes)
        })
    }

    /// The operator specializations that run last, past the fusions and the accumulator check.
    pub(super) fn specialize_tail(&mut self, edge: crate::dispatch_fast::quickening::SiteEdge<'_>) {
        // Last, so the fusions above and the accumulator check see each record's generated row.
        if !self.facts.wasm {
            specialize_plain_operators(
                &self.facts.decoded,
                self.facts.constants,
                &mut self.scanned.records,
                self.spec.int_kinds.as_ref(),
                &mut self.spec.int_speculating,
                edge,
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
        self.spec.entries = lane_entries(
            &self.facts.decoded,
            &self.scanned.exits,
            &self.scanned.accumulator_registers,
            min_run,
            !self.facts.wasm,
        );
        self.spec.returns_from_entry = self.scanned.accumulator_registers.first()
            == Some(&NO_ACCUMULATOR)
            && entry_run_returns(&self.facts.decoded, &self.scanned.exits);
    }

    /// The records of the finished view, with their string filters specialized and their declared
    /// feedback seeded.
    fn finish_records(
        &mut self,
        facts: &ViewFacts,
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    ) -> (
        SpecializedRegion,
        Box<[quench_runtime::vm::engine_types::StringCaseFilter]>,
    ) {
        let filters = string_case_filter::specialize(
            heap,
            self.facts.constants,
            &self.facts.decoded,
            &mut self.scanned.records,
        );
        let records = SpecializedRegion::new(
            std::mem::take(&mut self.scanned.records).into_boxed_slice(),
            facts.feedback,
        );
        seed_declared_feedback(self.facts.function, &self.facts.decoded, &records);
        (records, filters)
    }

    /// The finished lane view: the records with their string filters and feedback, and the
    /// tier and cell state every view starts with.
    pub(super) fn into_view(
        mut self,
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
        sites: &[quench_runtime::bytecode::FieldSite],
        tiers: &'static Tiers,
        function_id: u32,
    ) -> LaneView {
        let facts = ViewFacts::project(&self.facts.decoded, sites, &self.spec.loops);
        let (records, string_case_filters) = self.finish_records(&facts, heap);
        LaneView {
            function: quench_rows::FunctionId::from_raw(function_id),
            start: std::cell::Cell::new(records.base()),
            loop_at_backedge: loop_backedge_index(&self.spec.loops),
            field_records: facts.fields.into_boxed_slice(),
            name_records: facts.names.into_boxed_slice(),
            this_rows: facts.this_rows,
            activation: ActivationShape::of(self.facts.function),
            memory_register: self.facts.memory_register.map(quench_runtime::bytecode::Register::raw),
            plain_backward_jump_sites: facts.backward_jumps,
            speculative_registers: self.spec.speculative_registers(),
            keyed: Default::default(),
            keyed_retired: Default::default(),
            keyed_demands: Default::default(),
            keyed_calls: Default::default(),
            records,
            tiers,
            cap: quench_rows::depth_state::CapFor::of(quench_runtime::jit_mode::process()),
            target_body: std::cell::OnceCell::new(),
            _string_case_filters: string_case_filters,
            prologue: SpecializedRegion::fresh_prologue(),

            record_hints: Default::default(),
            baked_hints: Default::default(),
            baked_arms: Default::default(),
            tier: Default::default(),
            entry: crate::compiled::entry_cell::EntryCell::new(),
            accumulator_registers: self.scanned.accumulator_registers.into_boxed_slice(),
            int_speculating: self.spec.int_speculating.into_boxed_slice(),
            allocations: self.spec.allocations.into_boxed_slice(),
            placements: std::cell::UnsafeCell::new(self.spec.placements.into_boxed_slice()),
            entries: self.spec.entries,
            environment_window: self.spec.environment_window,
            returns_from_entry: self.spec.returns_from_entry,
            has_calls: facts.has_calls,
            loops: self.spec.loops,
            vector_regions: self.spec.vector_regions,
        }
    }
}
