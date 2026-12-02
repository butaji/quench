//! The passes of `derive_lane_view`, run in order on one [`Lane`]: the record scan's state,
//! which each pass reads and rewrites until the lane view takes it.
use super::*;

/// The farthest a fused record's reach may lie before a reader of the accumulator.
const FUSED_REACH: usize = 6;

/// The state the passes of one derivation share, from the record scan on.
pub(super) struct Lane<'a, 'live> {
    function: &'a Function,
    constants: &'a [Value],
    live: &'a dyn Fn() -> Option<
        &'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>,
    >,
    decoded: Vec<WideInstruction>,
    wasm: bool,
    loop_tier: bool,
    speculates: bool,
    resolves_names: bool,
    admits_returns: bool,
    memory_register: Option<u16>,
    entered: InstructionSet,
    records: Box<[LaneInstruction]>,
    selected: Vec<*const ()>,
    exits: Vec<bool>,
    reads_accumulator: Vec<bool>,
    accumulator_registers: Vec<u16>,
    produced: Vec<Option<u16>>,
    vector_regions: Box<[vector_region::VectorRegion]>,
    environment_window: Option<EnvironmentWindow>,
    loops: Box<[LoopSite]>,
    osr_rejections: Vec<(crate::compiled::RegionRejection, usize)>,
    loop_kernels: Box<[Box<loop_kernel::LoopKernel>]>,
    int_kinds: Option<int_kinds::IntKinds>,
    int_speculating: Vec<(u32, *const (), *const ())>,
    proven_counters: Vec<(u32, u16, bool)>,
    entries: Box<[u64]>,
    returns_from_entry: bool,
}

/// The register masks of `live`, which the lane derives on first use.
fn live_masks<'l>(
    live: &dyn Fn() -> Option<&'l std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
) -> Option<&'l quench_runtime::compile::liveness::RegisterMasks> {
    live().map(|masks| &**masks)
}

/// The direction and accumulator field (among `accs`) of the plain handler serving `op`
/// that `handler` is, for an instruction whose handler depends on its jump's direction.
fn plain_served(handler: *const (), op: u16, accs: &[u8]) -> Option<(bool, u8)> {
    [false, true].into_iter().find_map(|backward| {
        accs.iter()
            .copied()
            .find(|&acc| {
                handler_in_lane(backward, acc, usize::from(op))
                    .is_some_and(|served| handler == served.handler as *const ())
            })
            .map(|acc| (backward, acc))
    })
}

/// Whether the change at `head` can leave the reader at `pc` without the carry it expects.
fn hazard(fused_last: &[Option<usize>], head: usize, pc: usize, publishes: bool) -> bool {
    match fused_last[head] {
        Some(last) if last + 1 < pc => false,
        Some(last) if last + 1 == pc => !publishes,
        _ => true,
    }
}

/// Whether a record reads a field through `this`: the trusted rows' sites (`note_lane_this`).
// HAND-WRITTEN [op CallThisMethod; op SetThisField; op SetThisFieldStrict; dispatches per opcode or row]
// Why: matches SetThisField, SetThisFieldStrict and CallThisMethod opcodes by hand to see if a body reads through this.
// Delete by: a reads query on the staged this-field rows (staged/property.rs) answers this; the opcode list goes.
fn reads_through_this(
    decoded: &[WideInstruction],
    sites: &[quench_runtime::bytecode::FieldSite],
) -> bool {
    decoded.iter().any(|instruction| {
        matches!(
            instruction.op(),
            quench_runtime::bytecode::Op::SetThisField  // AUDIT(TOD-2539 #42) open work order (do it, then delete this comment; never delete it unfixed): Replace this match with the catalog method Op::field_store_with(strict, base) so store meaning is decided once.
                | quench_runtime::bytecode::Op::SetThisFieldStrict
                | quench_runtime::bytecode::Op::CallThisMethod
        ) || match instruction.field_lookup() {
            Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) => {
                base == quench_runtime::bytecode::FieldBase::THIS
            }
            Some(quench_runtime::bytecode::FieldLookup::Site(index)) => sites
                .get(index)
                .is_none_or(|site| site.base == quench_runtime::bytecode::FieldBase::THIS),
            None => false,
        } || [instruction.a(), instruction.b(), instruction.c()]
            .into_iter()
            .any(|word| {
                let operand = Operand(word);
                operand.kind() == Some(quench_runtime::bytecode::OperandKind::Field)
                    && sites
                        .get(usize::from(operand.payload()))
                        .is_none_or(|site| site.base == quench_runtime::bytecode::FieldBase::THIS)
            })
    })
}

/// The instructions whose field hints the lane records: the field accesses (`names` false) or the
/// global name accesses (`names` true), except a hookable loop header.
fn hinted_records(decoded: &[WideInstruction], loops: &[LoopSite], names: bool) -> Box<[u32]> {
    decoded
        .iter()
        .enumerate()
        .filter(|&(pc, instruction)| {
            holds_field_hint(instruction.op())
                && is_global_name_access(instruction.op()) == names
                && !loops
                    .iter()
                    .any(|site| site.hookable && site.header as usize == pc)
        })
        .map(|(pc, _)| pc as u32)
        .collect()
}

/// The loops' backedges, each with the first loop closing there, sorted by backedge.
fn loop_backedge_index(loops: &[LoopSite]) -> Box<[(u32, u32)]> {
    let mut loop_at_backedge: Vec<(u32, u32)> = loops
        .iter()
        .enumerate()
        .map(|(index, site)| (site.backedge, index as u32))
        .collect();
    loop_at_backedge.sort_unstable();
    loop_at_backedge.dedup_by_key(|&mut (backedge, _)| backedge);
    loop_at_backedge.into_boxed_slice()
}

/// The lane's prologue record: an empty instruction that the lane runs before the first one.
fn fresh_prologue() -> std::cell::UnsafeCell<LaneInstruction> {
    std::cell::UnsafeCell::new(LaneInstruction {
        handler: std::ptr::null(),
        operand: LaneOperand { imm: 0 },
        a: 0,
        b: 0,
        c: 0,
        call_link: std::cell::Cell::new(NO_CALL_LINK),
        mode: 0,
    })
}

/// The number of plain backward jumps in the body.
fn plain_backward_jump_count(decoded: &[WideInstruction]) -> usize {
    decoded
        .iter()
        .enumerate()
        .filter(|(pc, instruction)| {
            quench_runtime::staged::jumps(instruction.op())
                && instruction.jump_target() <= *pc as u32
        })
        .count()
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
        // A returning call is admitted by its function and host (`returning_call_admitted`), both fixed here.
        let admits_returns = quench_runtime::staged::call_complete::concrete_admits_returning_call(
            proper_tail_calls,
            function.strict,
        );
        // Each pass below reads instructions by PC; they are decoded once, here.
        let decoded: Vec<WideInstruction> = function.instructions().collect();
        // Only Wasm bodies access linear memory.
        let wasm = kind == quench_runtime::bytecode::ProgramKind::Wasm;
        let memory_register = wasm.then(|| memory_register(function)).flatten();
        let entered = entered_records(&decoded, function.parameter_end_pc);
        let resolves_names = function.has_dynamic_scope_access();
        // One function-wide fact, consulted per local load; it scans the whole body.
        let kept_arguments = std::cell::OnceCell::new();
        let Scanned {
            records,
            exits,
            reads_accumulator,
            accumulator_registers,
            produced,
        } = scan_records(Scan {
            function,
            decoded: &decoded,
            constants,
            live,
            memory_register,
            entries: &entered,
            wasm,
            resolves_names,
            kept_arguments: &kept_arguments,
        });
        // Each record's handler before any fusion: a record still holding it runs only its own instruction.
        let records = records.into_boxed_slice();
        let selected = records.iter().map(|record| record.handler).collect();
        Self {
            function,
            constants,
            live,
            decoded,
            wasm,
            loop_tier: plan.loop_sites,
            speculates: plan.speculates,
            resolves_names,
            admits_returns,
            memory_register,
            entered,
            records,
            selected,
            exits,
            reads_accumulator,
            accumulator_registers,
            produced,
            vector_regions: Box::default(),
            environment_window: None,
            loops: Box::default(),
            osr_rejections: Vec::new(),
            loop_kernels: Box::default(),
            int_kinds: None,
            int_speculating: Vec::new(),
            proven_counters: Vec::new(),
            entries: Box::default(),
            returns_from_entry: false,
        }
    }

    /// Runs of vector instructions execute as one record each (`vector_region`): placed
    /// before the fusions, which then leave each region's first record alone. Only a
    /// body with SIMD operators derives the liveness they read.
    pub(super) fn install_vector_regions(
        &mut self,
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    ) {
        let vectors = self.wasm
            && self.decoded.iter().any(|instruction| {
                quench_runtime::staged::wasm_simd(instruction.op())
                    || quench_runtime::staged::wasm_simd_shuffle(instruction.op())
            });
        let regions: Box<[vector_region::VectorRegion]> = match vectors.then(self.live).flatten() {
            Some(live) => vector_region::vector_regions(
                &self.decoded,
                self.constants,
                heap,
                self.memory_register,
                live,
                &self.entered,
                &self.exits,
                &self.produced,
            ),
            None => Vec::new(),
        }
        .into_boxed_slice();
        for region in &regions {
            self.records[region.first()].handler = vector_region::region_handler() as *const ();
            self.records[region.first()].operand = LaneOperand { region };
        }
        self.vector_regions = regions;
    }

    /// A Wasm table follows its selected entry's jump, so every entry must run in the lane.
    pub(super) fn wasm_branch_tables(&mut self) {
        if !self.wasm {
            return;
        }
        for (pc, &instruction) in self.decoded.iter().enumerate() {
            if quench_runtime::staged::wasm_branch_table(instruction.op())
                && quench_runtime::bytecode::branch_table_entries(pc, instruction)
                    .any(|entry| self.exits[entry])
            {
                self.records[pc].handler = exit_lane as Handler as *const ();
                self.exits[pc] = true;
                self.reads_accumulator[pc] = false;
                self.accumulator_registers[pc] = NO_ACCUMULATOR;
            }
        }
    }

    /// The window, frame and capture specializations, then the loop sites of a JavaScript body.
    pub(super) fn specialize_sites(
        &mut self,
        function_id: u32,
        sites: &[quench_runtime::bytecode::FieldSite],
        diagnostics: (bool, &'static Tiers),
    ) {
        let _entry_jumps = branch_table_entry_records(&self.decoded);
        specialize_returning_binaries(&self.decoded, self.constants, &mut self.records);
        specialize_frame_locals(self.function, &mut self.records);
        specialize_captures(&mut self.records);
        // A Wasm view's records take no JavaScript context (`script_handler!`): it has no environment windows.
        self.environment_window = if self.wasm {
            None
        } else {
            specialize_environment_window(self.function, &self.decoded, &mut self.records)
        };
        (self.loops, self.osr_rejections) = if self.loop_tier && !self.wasm {
            install_loop_sites(
                function_id,
                self.function,
                &self.decoded,
                self.constants,
                sites,
                self.live,
                diagnostics,
                &mut self.records,
            )
        } else {
            Default::default()
        };
    }

    /// The script handlers of a JavaScript body, then its loop kernels.
    pub(super) fn specialize_script_handlers(&mut self) {
        // The fused records are script handlers; Wasm bodies run none.
        if !self.wasm {
            specialize_constant_returns(&mut self.records);
            specialize_script_calls(
                &mut self.records,
                self.function.undefined_register,
                self.admits_returns,
            );
            specialize_proved_arrays(&self.decoded, &mut self.records);
        }
        // Loop kernels take their test records last, keeping each record's final handler.
        // Every mode runs them: a loop a kernel takes keeps no tier site (`loop_sites`), since the
        // compiled tiers project the interpreter's fastest form of the loop, its kernel.
        self.loop_kernels = if self.wasm {
            Box::default()
        } else {
            let masks = live_masks(self.live);
            loop_kernel::install_loop_kernels(
                &self.decoded,
                self.constants,
                self.function,
                &self.exits,
                &mut self.records,
                masks,
            )
        };
    }

    /// The int32 kinds of the registers and the operator records they prove.
    pub(super) fn specialize_operators(&mut self) {
        // The int32 kinds of the registers (`int_kinds`), which pick the operator records' proven forms.
        // A loop kernel or vector region writes its registers from its own code, under no kind.
        self.int_kinds =
            (!self.wasm && self.loop_kernels.is_empty() && self.vector_regions.is_empty())
                .then(|| {
                    int_kinds::analyze(
                        &self.decoded,
                        self.constants,
                        live_masks(self.live),
                        usize::from(self.function.registers),
                        self.resolves_names,
                        self.speculates,
                        !self.function.handlers.is_empty(),
                    )
                })
                .flatten();
        if !self.wasm {
            // A plain `Binary` record with no accumulator field runs its operator's row rather than fusing
            // (`operator_row`): its operator and operand tests fold, which a fused pair's or chain's run-time
            // operator does not.
            let before: Vec<*const ()> = self.records.iter().map(|record| record.handler).collect();
            specialize_plain_operators(
                &self.decoded,
                self.constants,
                &mut self.records,
                true,
                self.int_kinds.as_ref(),
                &mut self.int_speculating,
            );
            for ((record, selected), before) in self
                .records
                .iter()
                .zip(self.selected.iter_mut())
                .zip(before)
            {
                if record.handler != before {
                    *selected = record.handler;
                }
            }
        }
    }

    /// The fusion passes, then the loop step and compare proofs. Returns the fused spans.
    pub(super) fn fuse_records(&mut self) -> Vec<(usize, usize)> {
        // Adjacent generated rows the staged pair list names run as one generated record.
        // Wasm records fuse too (a bit-field extraction then its i32 operator).
        // Records that read the accumulator wait for the pass at the end, past the
        // accumulator hazard check, which recognizes only generated rows.
        let fused = crate::jit_routes::jit().map_or_else(Vec::new, |routes| {
            (routes.fuse)(
                &mut self.records,
                &self.decoded,
                self.constants,
                live_masks(self.live),
                self.loop_tier,
                self.function.handlers.is_empty(),
            )
        });
        self.proven_counters = self
            .int_kinds
            .as_ref()
            .map(|kinds| {
                int_steps::prove_loop_steps(
                    &self.decoded,
                    self.constants,
                    &mut self.records,
                    kinds,
                    &mut self.int_speculating,
                )
            })
            .unwrap_or_default();
        if let Some(kinds) = self.int_kinds.as_ref() {
            prove_compare_jumps(
                self.constants,
                &mut self.records,
                kinds,
                &mut self.int_speculating,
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
        if self.wasm {
            return;
        }
        let changed: Vec<bool> = self
            .records
            .iter()
            .zip(&self.selected)
            .map(|(record, &selected)| record.handler != selected)
            .collect();
        let mut fused_last: Vec<Option<usize>> = vec![None; self.records.len()];
        for (head, last) in fused {
            fused_last[head] = Some(last);
        }
        for pc in 1..self.records.len() {
            let publishes = self.produced[pc - 1].is_some()
                && lane_frame::row_produces(self.decoded[pc - 1].op());
            if !(pc.saturating_sub(FUSED_REACH)..pc)
                .any(|head| changed[head] && hazard(&fused_last, head, pc, publishes))
            {
                continue;
            }
            let op = self.decoded[pc].op() as u16;
            let Some((backward, _)) = plain_served(
                self.records[pc].handler,
                op,
                &[ACC_A, ACC_B, ACC_C, ACC_PAIR],
            ) else {
                continue;
            };
            if let Some(plain) = handler_in_lane(backward, ACC_NONE, usize::from(op)) {
                self.records[pc].handler = plain.handler as *const ();
            }
        }
    }

    /// The operator specializations that run last, past the fusions and the accumulator check.
    pub(super) fn specialize_tail(&mut self) {
        // Last, so the fusions above and the accumulator check see each record's generated row.
        if !self.wasm {
            specialize_plain_operators(
                &self.decoded,
                self.constants,
                &mut self.records,
                false,
                None,
                &mut self.int_speculating,
            );
            specialize_register_operands(&mut self.records);
        }
    }

    /// The lane's entry bitset (a record that runs far enough and reads no accumulator) and
    /// whether the entry run returns.
    pub(super) fn run_entries(&mut self) {
        // A resumed JavaScript loop body's straight tail jumps back to its head, so its run
        // continues there; a Wasm body resumes nowhere, and following its jumps only made more
        // of its PCs entries, whose lane runs a `return_call` chain left at once (TOD-19:
        // `return_call_ref.wast` 510 -> 797 ms).
        let min_run = if closes_loop(&self.decoded, &self.exits) {
            LANE_ENTRY_MIN_RUN
        } else {
            LANE_ENTRY_MIN_CALL_RUN
        };
        let runs = runs_ahead_in_lane(&self.decoded, &self.exits, min_run, !self.wasm);
        let mut entries = vec![0u64; runs.len().div_ceil(u64::BITS as usize)];
        for (pc, (run, reads)) in runs.iter().zip(&self.reads_accumulator).enumerate() {
            if *run >= min_run && !reads {
                entries[pc / u64::BITS as usize] |= 1 << (pc % u64::BITS as usize);
            }
        }
        self.entries = entries.into_boxed_slice();
        self.returns_from_entry = self.reads_accumulator.first() == Some(&false)
            && entry_run_returns(&self.decoded, &self.exits);
    }

    /// The finished lane view: the records with their string filters and feedback, and the
    /// tier and cell state every view starts with.
    pub(super) fn into_view(
        mut self,
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
        sites: &[quench_runtime::bytecode::FieldSite],
        tiers: &'static Tiers,
    ) -> LaneView {
        let string_case_filters =
            string_case_filter::specialize(heap, self.constants, &self.decoded, &mut self.records);
        let records = Records::new(
            self.records,
            self.decoded.iter().fold(false, |seen, instruction| {
                seen || has_operand_feedback(instruction.op())
            }),
        );
        seed_declared_feedback(self.function, &records);
        let (field_records, name_records) = (
            hinted_records(&self.decoded, &self.loops, false),
            hinted_records(&self.decoded, &self.loops, true),
        );
        let first = records.base();
        let loop_at_backedge = loop_backedge_index(&self.loops);
        LaneView {
            records,
            entries: self.entries,
            tiers,
            memory_register: self.memory_register,
            activation: ActivationShape::of(self.function),
            this_rows: reads_through_this(&self.decoded, sites),
            target_body: std::cell::OnceCell::new(),
            _string_case_filters: string_case_filters,
            environment_window: self.environment_window,
            returns_from_entry: self.returns_from_entry,
            loops: self.loops,
            loop_at_backedge,
            vector_regions: self.vector_regions,
            _loop_kernels: self
                .loop_kernels
                .into_iter()
                .map(|kernel| kernel as Box<dyn std::any::Any>)
                .collect(),
            start: std::cell::Cell::new(first),
            prologue: fresh_prologue(),
            tier_direct: std::cell::Cell::new(None),
            tier: std::cell::OnceCell::new(),
            entry: crate::compiled::entry_cell::EntryCell::new(),
            accumulator_registers: self.accumulator_registers.into_boxed_slice(),
            plain_backward_jump_sites: plain_backward_jump_count(&self.decoded),
            osr_rejections: (!self.osr_rejections.is_empty())
                .then(|| self.osr_rejections.into_boxed_slice()),
            field_records,
            name_records,
            int_speculating: self.int_speculating.into_boxed_slice(),
            proven_counters: self.proven_counters.into_boxed_slice(),
            speculative_registers: self
                .int_kinds
                .as_ref()
                .map(|kinds| kinds.speculative().collect())
                .unwrap_or_default(),
        }
    }
}
