use super::*;

/// The type of an own-direct field read at `pc` of `instructions`: the register it reads and the shape it proves.
pub(super) fn own_field_shape(
    instructions: &[WideInstruction],
    global_reads: &quench_runtime::vm::global_facts::GlobalReads,
    fields: &FieldSites,
    pc: usize,
) -> Option<(Register, u32)> {
    let instruction = instructions[pc];
    if !matches!(
        crate::compiled::decoded(instruction),
        Some(quench_runtime::staged::Operation::GetField { .. })
    ) || instruction.result_flags() != 0
    {
        return None;
    }
    // A native method's read names its holder's function whatever its receiver (`fold_native_member`):
    // a string primitive's `charCodeAt` proves no object shape of it.
    if matches!(
        global_reads.get(&pc),
        Some(quench_runtime::vm::global_facts::GlobalRead::NativeMember { .. })
    ) {
        return None;
    }
    let FieldLookup::Atom {
        base, cache_site, ..
    } = instruction.field_lookup()?
    else {
        return None;
    };
    let [field] = site_loads(fields, cache_site)?.as_slice() else {
        return None;
    };
    field
        .own_direct()
        .then_some((base.register_index()?, field.shape))
}

impl Lowering<'_, '_> {
    /// Marks the registers the unit's `instructions` write, among the `count` the region has (`Flow::written`).
    pub(super) fn mark_written(&mut self, instructions: &[WideInstruction], count: usize) {
        for instruction in instructions {
            for register in writes(*instruction)
                .into_iter()
                .map(usize::from)
                .filter(|r| *r < count)
            {
                self.flow.written.insert(register);
            }
        }
    }

    /// The types the entry's registers take before the walk: what the function's parameters, declarations and closed-world
    /// facts require of them, and the function's declared types the entry checks (`lower`).
    pub(super) fn seed_entry_types(
        &mut self,
        request: &RegionSpecializer<'_>,
        prepared: &Prepared<'_>,
    ) -> Vec<Type> {
        let RegionPlan {
            coverage,
            completion,
            ..
        } = request.plan;
        let (program, function) = (self.inputs.program, prepared.function);
        self.mark_written(&prepared.instructions, prepared.count);
        let mut initial = completion.initial_types(prepared.count, usize::from(function.params));
        if let Coverage::Loop {
            header, backedge, ..
        } = coverage
        {
            seed_constant_entries(
                &prepared.instructions,
                program,
                (header, backedge),
                &mut initial,
            );
        }
        let heap = literals::heap_primitive_pcs(
            prepared.entry_pc,
            &initial,
            &prepared.instructions,
            &prepared.leaders,
            &program.constants,
            self.analysis.native_calls,
            &self.analysis.raises,
        );
        if !completion.numeric() {
            self.seed_declared_types(function, &heap, &mut initial);
        }
        initial
    }

    /// Seeds a body's `initial` entry types from its function's parameters and declarations, and keeps the declarations
    /// its entry checks (`Declared`). `heap` is the PCs of its string and BigInt operators.
    pub(super) fn seed_declared_types(
        &mut self,
        function: &quench_runtime::bytecode::Function,
        heap: &BitSet,
        initial: &mut Vec<Type>,
    ) {
        let (program, vm, function_id, generic) = (
            self.inputs.program,
            self.inputs.vm,
            self.inputs.function_id,
            self.inputs.generic,
        );
        scalar::require_entry_types(
            program,
            function,
            &self.inputs.unit.instructions,
            |pc| generic.contains(&entry_leave(self.inputs.unit)) || heap.contains(pc),
            &self.flow.written,
            initial,
        );
        scalar::declared_entry_types(function, &self.flow.written, initial);
        int_inputs::closed_entry_types(vm, function_id, function, initial);
        self.declared.declared_definitions = declared::declared_local_types(program, function);
        int_inputs::closed_local_types(
            vm,
            function_id,
            function,
            &mut self.declared.declared_definitions,
        );
        self.declared.declared_this = declared::declared_this(program, function);
        self.declared.declared_rest =
            declared::declared_rest_read(program, function, &self.flow.written);
        self.declared.declared_members =
            declared::declared_member_reads(program, function, &self.flow.written);
        self.declared.declared_member_start = function.source_span.map(|span| span.start);
    }

    /// The region's facts and its loops' preparation before the walk: the registers' types at each leader, the
    /// intrinsic calls, the call budget, the selected entry's refinement and the loops' hoists (`lower`).
    pub(super) fn analyze_loops(
        &mut self,
        request: &RegionSpecializer<'_>,
        prepared: &Prepared<'_>,
        mut initial: Vec<Type>,
    ) {
        let RegionSpecializer {
            fields,
            global_reads,
            direct,
            ..
        } = *request;
        let own_shape =
            |pc: usize| own_field_shape(&prepared.instructions, global_reads, fields, pc);
        self.analysis.facts = super::super::facts::analyze(
            prepared.entry_pc,
            &initial,
            &prepared.instructions,
            &prepared.leaders,
            &self.inputs.program.constants,
            &writes,
            &own_shape,
            self.analysis.native_calls,
            &self.analysis.raises,
            super::super::facts::Seeds::observing(self.inputs.observed),
        );
        self.hoists.intrinsics =
            native_calls::intrinsic_calls(self.inputs.unit, global_reads, |pc| {
                direct.contains_key(&pc)
            });
        let loops = local_loops(
            self.inputs.unit,
            &self.inputs.program.constants,
            prepared.entry_pc,
            &self.hoists.intrinsics,
            global_reads,
        );
        self.open_call_budget();
        if self.analysis.coverage.selected_entry() {
            self.refine_selected_entry(prepared, &loops, &own_shape, &mut initial);
        }
        self.prepare_loops(request, prepared, &loops, &initial, &own_shape);
    }

    /// One entry query of the call depth replaces each binding's helper with its cached
    /// target probe (`cached_call_target`). A completed call leaves the depth it found.
    pub(super) fn open_call_budget(&mut self) {
        let unit = self.inputs.unit;
        if !self.analysis.completion.numeric()
            && unit
                .frames
                .iter()
                .any(|frame| frame.target.callee == CalleeBinding::Function)
        {
            let helper = self
                .inputs
                .helpers
                .target(&mut self.builder, LaneHelper::CallBudget);
            self.effects.call_budget = Some(emit_lane_helper_call(
                &mut self.builder,
                self.values.payload,
                helper,
                &[],
            ));
        }
    }

    /// The forward edges and loop carries of the region's block leaders, and the handler blocks no edge enters (`lower`).
    pub(super) fn link_blocks(&mut self, prepared: &Prepared<'_>) {
        let (instructions, leaders, entry_pc) =
            (&prepared.instructions, &prepared.leaders, prepared.entry_pc);
        (self.flow.forward, self.flow.sealable) =
            edges::leader_edges(instructions, leaders, entry_pc);
        self.loops.loop_carry = loop_carries(instructions, leaders, entry_pc);
        // No forward edge of the bytecode's enters a handler's block: its proofs are none, and it
        // seals once the region ends.
        for (pc, catch) in self
            .analysis
            .catches
            .iter()
            .enumerate()
            .filter_map(|(pc, catch)| Some((pc, (*catch)?)))
        {
            self.flow.forward[catch.target] = None;
            self.flow.sealable.remove(catch.target);
            // A throw of an inlined callee reaches its caller's handler block after the walk passed
            // it: the block is lowered when the walk reaches it, as one an edge entered.
            if catch.target < pc {
                self.flow.entered.insert(catch.target);
            }
        }
        self.flow.entered.insert(entry_pc);
        self.effects.stable.start = entry_pc;
    }

    /// Fills the latches that already-conforming backedges meet before their common fault poll.
    pub(super) fn close_poll_latches(&mut self) {
        for (header, latch) in std::mem::take(&mut self.effects.poll_latches).iter() {
            if let Some(latch) = latch {
                self.builder.switch_to_block(*latch);
                self.emit_fault_poll();
                self.goto(header, &[]);
            }
        }
    }

    /// Fills the walk's leaves, call-out stop, exits and epilogue, and returns the exit table of the unit's leaves, where its
    /// exit fill does not decline (`lower`).
    pub(super) fn complete_region(&mut self, marks: &mut CensusMarks) -> Option<ExitTable> {
        marks.part(self, clif_census::Part::Tail);
        let named = self.named_leaves();
        self.fill_guard_leaves();
        marks.part(self, clif_census::Part::Leaves);
        self.fill_call_out_stop();
        if self.fill_exits().is_none() {
            declined("an exit fill declines", usize::MAX);
            return None;
        }
        let exits = ExitTable::of_unit(
            self.inputs.unit,
            |pc, frame| self.inlined_stores(pc, frame),
            |pc| named.get(pc).copied().flatten(),
        );
        marks.part(self, clif_census::Part::Exits);
        self.close_epilogue();
        marks.finish(self, self.inputs.function_id);
        Some(exits)
    }

    /// Fills the failure block of each guard the walk made, leaving from the state the guard had.
    pub(super) fn fill_guard_leaves(&mut self) {
        let function_id = self.inputs.function_id;
        for GuardExit {
            block,
            values,
            homed,
            virtuals,
            pc,
            line,
            ..
        } in self.take_leaves()
        {
            self.switch_to(block, true);
            if self.inputs.helpers == LaneHelpers::Ahead
                && quench_runtime::trace::Channel::AotLanes.on()
            {
                eprintln!(
                    "aot-lanes: function {function_id}: a leave at {pc} (lowering line {line})"
                );
            }
            let mut leaving = State {
                values,
                proofs: LocalProofs {
                    homed,
                    ..LocalProofs::default()
                },
                refinements: smallvec::SmallVec::new(),
                virtuals,
            };
            self.record_line(line);
            self.leave_at(&mut leaving, pc);
        }
    }

    /// Fills the stop block, which writes its word and leaves stopped, and the epilogue every other stop shares.
    pub(super) fn close_epilogue(&mut self) {
        let (leave, stop) = (self.analysis.leave, self.analysis.stop);
        self.builder.switch_to_block(stop);
        let word = self.builder.block_params(stop)[0];
        let status = self.raw_const(Lane::I32, i64::from(NATIVE_JS_STOPPED));
        self.leave_with(status, Some(word));
        self.builder.switch_to_block(leave);
        let results = self.builder.block_params(leave).to_vec();
        self.flush_trips();
        self.leave(&results);
    }

    /// Whether the lowered region is valid and finishes as its coverage needs; a body that does not finish declines (`lower`).
    pub(super) fn region_finishes(&self) -> bool {
        // A lane body is a whole function body and must complete; so must an inlined unit, whose
        // callees rejoin it. A loop or range over the function's own code completes by its exits
        // and backedge, which the plan emits where the interpreter resumes.
        let must_finish = match self.analysis.coverage {
            Coverage::Prefix | Coverage::PrefixFrom(_) | Coverage::Full => true,
            Coverage::Loop { .. } => !self.inputs.unit.frames.is_empty(),
        };
        if !self.flow.valid
            || (self.analysis.completion.status_and_pc() && must_finish && !self.flow.finishes)
        {
            if self.flow.valid {
                declined("the body does not finish", usize::MAX);
            }
            return false;
        }
        true
    }

    /// Takes the region's results, polls and Stable facts, which its publication keeps once the builder finalizes.
    pub(super) fn take_parts(&mut self, prepared: &Prepared<'_>) -> Taken {
        let (coverage, completion) = (self.analysis.coverage, self.analysis.completion);
        let summarized = completion == Completion::Body && matches!(coverage, Coverage::Prefix);
        let number_result = completion.numeric().then(|| self.finish_number_returns());
        let summary = summarized.then(|| TypeSummary {
            result: self.returned_type(&prepared.instructions, &prepared.leaders, &writes),
        });
        let native = self.effects.native;
        let hoists_arrays = !self.loops.loop_arrays.is_empty();
        let polls = std::mem::take(&mut self.effects.polls);
        let reentries = std::mem::take(&mut self.effects.reentries);
        let stable = self.effects.stable.take();
        Taken {
            number_result,
            summary,
            native,
            hoists_arrays,
            polls,
            reentries,
            stable,
        }
    }

    /// The selected entry's refinement of its inputs: the loop-carried types the backedge proves, the entering edge's
    /// integer induction bounds, and the inductive inputs the facts refine (`lower`).
    pub(super) fn refine_selected_entry(
        &mut self,
        prepared: &Prepared<'_>,
        loops: &[(usize, usize)],
        own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
        initial: &mut Vec<Type>,
    ) {
        let (instructions, leaders) = (&prepared.instructions, &prepared.leaders);
        self.flow.written = self
            .analysis
            .facts
            .written(instructions, &writes, prepared.count);
        let mut refined = self.carry_backedge_types(initial);
        refined |= self.refine_induction_inputs(instructions[prepared.entry_pc], initial);
        refined |= self.seed_loop_ints(initial, loops);
        if refined {
            self.analysis.facts = super::super::facts::analyze(
                prepared.entry_pc,
                initial,
                instructions,
                leaders,
                &self.inputs.program.constants,
                &writes,
                own_shape,
                self.analysis.native_calls,
                &self.analysis.raises,
                super::super::facts::Seeds::observing(self.inputs.observed),
            );
        }
        self.refine_inductive_inputs(initial, instructions, leaders, loops, own_shape);
    }

    /// Takes the numeric types the backedge carries into the caller's registers' `initial` types; whether any changed.
    pub(super) fn carry_backedge_types(&self, initial: &mut [Type]) -> bool {
        // Backedge definitions choose a numeric entry signature. Conformance
        // proves the external input once; every subsequent edge carries the
        // same verified SSA view. This is an admission requirement, not a fact
        // assumed about the source program (a declared parameter type is checked
        // the same way: `scalar::declared_entry_types`).
        let mut refined = false;
        for (input, carried) in initial
            .iter_mut()
            .take(usize::from(self.inputs.unit.caller_registers))
            .zip(self.analysis.facts.backedge().iter().map(|ty| ty.machine()))
        {
            if matches!(carried, Type::INT32 | Type::NUMBER) && *input != carried {
                *input = carried;
                refined = true;
            }
        }
        refined
    }

    /// An integer induction value can compare against an invariant integer
    /// input directly. This selects a checked entry contract; a fractional
    /// or wider bound resumes the original header with its value unchanged.
    pub(super) fn refine_induction_inputs(
        &self,
        instruction: WideInstruction,
        initial: &mut [Type],
    ) -> bool {
        let mut refined = false;
        if self.analysis.facts.backedge().is_empty() || !is_ordered_compare_jump(instruction) {
            return false;
        }
        let operands = [instruction.operand_b(), instruction.operand_c()];
        if operands
            .iter()
            .any(|operand| self.int32_at_backedge(*operand))
        {
            for register in operands
                .into_iter()
                .filter_map(Operand::register_index)
                .filter(|register| {
                    *register < self.inputs.unit.caller_registers
                        && !self.flow.written.contains(usize::from(*register))
                })
            {
                if initial[usize::from(register)] == Type::NUMBER {
                    initial[usize::from(register)] = Type::INT32;
                    refined = true;
                }
            }
        }
        refined
    }

    /// Whether `operand` is an int32 in the facts the backedge carries.
    pub(super) fn int32_at_backedge(&self, operand: Operand) -> bool {
        super::super::facts::operand_type(&self.inputs.program.constants, operand, |register| {
            self.analysis
                .facts
                .backedge()
                .get(usize::from(register))
                .copied()
                .unwrap_or(Type::ANY)
        })
        .is_int32()
    }
}

/// Whether `instruction` is a compare and jump on an ordering relation, which an integer induction value can decide.
pub(super) fn is_ordered_compare_jump(instruction: WideInstruction) -> bool {
    matches!(
        crate::compiled::decoded(instruction),
        Some(quench_runtime::staged::Operation::CompareJump { .. })
    ) && matches!(
        super::super::operations::NumberRelation::from_operator(
            instruction.binary_operator_field()
        ),
        Some(
            super::super::operations::NumberRelation::LessThan
                | super::super::operations::NumberRelation::LessEqual
                | super::super::operations::NumberRelation::GreaterThan
                | super::super::operations::NumberRelation::GreaterEqual
        )
    )
}

impl Lowering<'_, '_> {
    /// The loops' prepared facts and arrays before the walk: the loop inputs and object latches the facts refine, the
    /// hoisted reads and arrays each loop keeps, its strings and fields, and the ranges the entry proves (`lower`).
    pub(super) fn prepare_loops(
        &mut self,
        request: &RegionSpecializer<'_>,
        prepared: &Prepared<'_>,
        loops: &[(usize, usize)],
        initial: &[Type],
        own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    ) {
        let (instructions, leaders) = (&prepared.instructions, &prepared.leaders);
        self.refine_loop_inputs(
            prepared.entry_pc,
            initial,
            instructions,
            leaders,
            loops,
            own_shape,
        );
        self.require_object_latches(instructions, leaders, loops);
        for &pc in request.generic {
            self.analysis.facts.widen(pc);
        }
        if !self.analysis.completion.numeric() {
            self.flow.entry = Some(self.entry_facts(instructions, loops, leaders));
        }
        self.preliminary_hoists(request, prepared, loops, initial, own_shape);
        self.keep_loop_arrays(request, prepared, loops);
        self.prove_loop_ranges(prepared, loops, initial, own_shape);
    }

    /// The loops' invariant reads from a preliminary run of the facts over the arrays they index without their captured reads.
    pub(super) fn preliminary_hoists(
        &mut self,
        request: &RegionSpecializer<'_>,
        prepared: &Prepared<'_>,
        loops: &[(usize, usize)],
        initial: &[Type],
        own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    ) {
        let (instructions, leaders, entry_pc) =
            (&prepared.instructions, &prepared.leaders, prepared.entry_pc);
        let (unit, coverage) = (self.inputs.unit, self.analysis.coverage);
        // A preliminary run of the facts over the arrays the loops index without their captured reads
        // (`loop_arrays` before the hoists): a typed or double view's store the run proves a Number store
        // changes no length, so it does not keep a loop's `length` from its entry (`invariant_reads`).
        self.loops.loop_arrays = loop_arrays::loop_arrays(
            unit,
            loops,
            leaders,
            |_, _| false,
            |at| self.held_field(at),
            self.analysis.views,
            request.typed_kinds,
            request.typed_captures,
            &self.hoists.intrinsics,
            |pc| coverage.lowered(pc),
        );
        self.flow.entering = self.entering_ranges(entry_pc);
        self.flow.entering =
            self.kept_entering(entry_pc, initial, instructions, leaders, own_shape);
        let preliminary =
            self.prove_ranges(entry_pc, initial, instructions, leaders, own_shape, loops);
        let quiet_store = |pc: usize| {
            preliminary.numeric_store(pc)
                && self.typed_access(pc) == Some(super::super::facts::TypedAccess::Store)
        };
        let hoists = invariant_reads(
            self.inputs.program,
            unit,
            loops,
            &self.hoists.intrinsics,
            &quiet_store,
            request.global_reads,
        );
        self.hoists.hoists = hoists;
    }

    /// The loops' arrays and strings their entering edges hoist: the arrays no string or entry string base holds.
    pub(super) fn keep_loop_arrays(
        &mut self,
        request: &RegionSpecializer<'_>,
        prepared: &Prepared<'_>,
        loops: &[(usize, usize)],
    ) {
        let (instructions, leaders) = (&prepared.instructions, &prepared.leaders);
        let (unit, coverage) = (self.inputs.unit, self.analysis.coverage);
        self.loops.loop_arrays = loop_arrays::loop_arrays(
            unit,
            loops,
            leaders,
            |header, at| {
                self.hoists.hoists.get(&header).is_some_and(|reads| {
                    reads.iter().any(|read| {
                        read.pc == at
                            && read.owner.is_none()
                            && matches!(
                                crate::compiled::performed(&instructions[at]),
                                Some(quench_runtime::staged::Operation::LoadCapture { .. })
                            )
                    })
                })
            },
            |at| self.held_field(at),
            self.analysis.views,
            request.typed_kinds,
            request.typed_captures,
            &self.hoists.intrinsics,
            |pc| coverage.lowered(pc),
        );
        let arrays = std::mem::take(&mut self.loops.loop_arrays);
        self.loops.loop_arrays = arrays.into_iter().filter(|array| !self.string_base(array)
            && !matches!(array.source, ArraySource::Register(register) if request.string_entries.contains(&register))).collect();
        self.loops.loop_strings =
            loop_strings::loop_strings(unit, loops, &self.hoists.intrinsics, |pc| {
                coverage.lowered(pc)
            });
    }

    /// The ranges the entry proves, the loops' fields, and the hoisted reads in the order their admissions need.
    pub(super) fn prove_loop_ranges(
        &mut self,
        prepared: &Prepared<'_>,
        loops: &[(usize, usize)],
        initial: &[Type],
        own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    ) {
        let (instructions, leaders, entry_pc) =
            (&prepared.instructions, &prepared.leaders, prepared.entry_pc);
        let unit = self.inputs.unit;
        self.flow.entering = self.entering_ranges(entry_pc);
        self.flow.entering =
            self.kept_entering(entry_pc, initial, instructions, leaders, own_shape);
        self.analysis.ranges =
            self.prove_ranges(entry_pc, initial, instructions, leaders, own_shape, loops);
        self.loops.arrays_fixed = self.arrays_stay_put(leaders, &writes);
        self.loops.loop_fields = loop_fields(self.inputs.program, unit, loops);
        for field in &self.loops.loop_fields {
            self.hoists
                .hoists
                .entry(field.header)
                .or_default()
                .push(InvariantRead {
                    pc: field.reads[0],
                    owner: Some(field.owner),
                    rooted: false,
                    callee: None,
                });
        }
        // Field admissions establish the actual counterpart types used to select
        // capture views. Callee reads/bindings must precede their inlined captures.
        for reads in self.hoists.hoists.values_mut() {
            reads.sort_by_key(|read| {
                (
                    matches!(
                        crate::compiled::performed(&instructions[read.pc]),
                        Some(quench_runtime::staged::Operation::LoadCapture { .. })
                    ),
                    matches!(
                        unit.origins[read.pc],
                        super::super::lane_unit::Origin::Inlined { .. }
                    ),
                )
            });
        }
    }

    /// Whether the unit's origin at `pc` is a caller's PC, which an entry starts at.
    fn starts_at_caller(&self, pc: usize) -> bool {
        matches!(
            self.inputs.unit.origins.get(pc),
            Some(super::super::lane_unit::Origin::Caller(_))
        )
    }

    /// The entry block of the selected region: the entry's guards and conformance, and its native admission of the
    /// hoisted reads, which returns the entry types a proven caller established (`lower`).
    pub(super) fn enter_entry(&mut self, prepared: &Prepared<'_>) -> Option<Box<[Type]>> {
        let (pc, count, coverage, completion) = (
            prepared.entry_pc,
            prepared.count,
            self.analysis.coverage,
            self.analysis.completion,
        );
        let block = self.builder.create_block();
        self.goto(block, &[]);
        self.builder.switch_to_block(block);
        self.begin_trips();
        if !self.starts_at_caller(pc) {
            return None;
        }
        self.load_entry_window(
            count,
            prepared.function,
            completion,
            pc,
            self.values.registers_base,
        );
        let target = self.analysis.blocks.get(pc).copied().flatten()?;
        let mut state = State::canonical(count);
        if let Some(budget) = self.effects.call_budget {
            self.admit_call_budget(&state, pc, budget);
        }
        if completion.numeric() {
            self.enter_numeric_parameters(&mut state, pc, &prepared.parameters);
        }
        if self.values.fault_poll {
            self.admit_fault_poll(&state, pc, self.values.interrupt);
        }
        let proven_types = self.seed_proven_entry(&mut state, pc, prepared.function);
        self.entry_conform(&mut state, pc, coverage);
        self.hoist_proven_entry(&mut state, pc);
        self.goto(target, &[]);
        Some(proven_types)
    }

    /// Admits the entry when the publication's interrupt page is available. Publication lends a resumable page for this
    /// entire no-GC entry. If unavailable, leave before any guest effect through ordinary recovery.
    pub(super) fn admit_fault_poll(&mut self, state: &State, pc: usize, interrupt: ir::Value) {
        let miss = self.guard_exit(state, pc as u32);
        let available = self.raw_compare_imm(Relation::NotEqual, interrupt, 0);
        emit_js_guard(&mut self.builder, available, miss);
    }

    /// Hoists the invariant reads of a region whose sole entry is this loop header. Such a region has no earlier source
    /// edge on which to hoist them, so they are admitted on the native entry edge, before the header and every possible
    /// loop effect. A failed entry proof declines the region (the lane runs the header itself), not an exit: the old
    /// lowering's entry admission declines the same arrays. A bounded range reads its fields at their sites; hoisting them
    /// to a shared entry guard would make every call leave at the entry.
    pub(super) fn hoist_proven_entry(&mut self, state: &mut State, pc: usize) {
        self.flow.proving_entry = true;
        self.hoist_entry(state, pc);
        self.flow.proving_entry = false;
    }

    /// Admits the entry when the call budget covers the region's recovery depth. Every body edge is dominated by this
    /// admission. The closed region cannot change thread call depth before leaving to materialize.
    pub(super) fn admit_call_budget(&mut self, state: &State, pc: usize, budget: ir::Value) {
        let depth = self.inputs.unit.recovery_depth().max(1) as i64;
        let admitted = self.raw_compare_imm(Relation::UnsignedGreaterEqual, budget, depth);
        let miss = self.guard_exit(state, pc as u32);
        emit_js_guard(&mut self.builder, admitted, miss);
    }

    /// Loads the entry's register window: the parameters of a numeric entry, the live caller registers of a body entry,
    /// and `undefined` for every other register, each defined as its tagged variable.
    pub(super) fn load_entry_window(
        &mut self,
        count: usize,
        function: &quench_runtime::bytecode::Function,
        completion: Completion,
        pc: usize,
        registers_base: ir::Value,
    ) {
        let undefined = self.raw_const(Lane::I64, Value::UNDEFINED.to_bits() as i64);
        for register in 0..count {
            // A numeric entry's window holds its parameters alone; a scalar entry has none.
            let in_window = match completion {
                Completion::Scalar(_) => false,
                Completion::Number => register < usize::from(function.params),
                Completion::Body => {
                    register < usize::from(self.inputs.unit.caller_registers)
                        && self.is_live(pc, register as Register)
                }
            };
            let bits = if in_window {
                self.raw_load(
                    Lane::I64,
                    regions::frame(),
                    registers_base,
                    register_offset(register as Register),
                )
            } else {
                undefined
            };
            self.builder
                .def_var(self.values.registers.tagged[register], bits);
        }
    }

    /// Seeds a proven entry's argument types into `state` and returns them as the entry's proven types. A proven entry's
    /// caller proved each argument has its parameter's entry type (`call_frames::call_target`), so the guards those types
    /// make are not run: the state holds them, and the entry conform proves them with no test. A shape is not held this
    /// way: its guard runs in every entry.
    pub(super) fn seed_proven_entry(
        &mut self,
        state: &mut State,
        pc: usize,
        function: &quench_runtime::bytecode::Function,
    ) -> Box<[Type]> {
        if !self.inputs.vm.proven_entry {
            return Box::default();
        }
        let entered: Vec<Type> = self
            .analysis
            .facts
            .at(pc)
            .map(|types| {
                types
                    .iter()
                    .copied()
                    .take(usize::from(function.params))
                    .collect()
            })
            .unwrap_or_default();
        for (index, ty) in entered.iter().copied().enumerate() {
            if !self.is_live(pc, index as Register) || ty.object_shape().is_some() {
                continue;
            }
            state.values[index] = RegisterFact {
                tagged: state.values[index].tagged,
                ..RegisterFact::definition(ty, Representation::Tagged)
            };
        }
        entered.into_boxed_slice()
    }

    /// Walks the instructions of the selected region from its entry: each reachable lowered PC is lowered in order, and the
    /// walk's last path exits at the coverage's exit (`lower`).
    pub(super) fn walk(&mut self, prepared: &Prepared<'_>, marks: &mut CensusMarks) {
        let (coverage, count) = (self.analysis.coverage, prepared.count);
        let mut state = State::canonical(count);
        let mut reachable = false;
        for (pc, instruction) in prepared.instructions.iter().copied().enumerate() {
            if !coverage.lowered(pc) {
                continue;
            }
            if let Some(block) = self.analysis.blocks[pc] {
                reachable = self.enter_block(&mut state, pc, block, reachable, count);
            }
            if !reachable {
                continue;
            }
            self.flow.at = pc;
            marks.edges(self);
            reachable = self.instruction(&mut state, pc, instruction);
            marks.operation(self, pc, instruction);
        }
        if reachable {
            self.exit(
                &mut state,
                coverage.exit_pc(prepared.instructions.len()) as u32,
            );
        }
    }

    /// Enters the block of the leader at `pc`: the walk's fallthrough into it where `reachable`, then its entry state where
    /// an edge enters it. Whether the walk continues in it.
    pub(super) fn enter_block(
        &mut self,
        state: &mut State,
        pc: usize,
        block: ir::Block,
        reachable: bool,
        count: usize,
    ) -> bool {
        if reachable {
            self.hoist_entry(state, pc);
            self.conform(state, pc);
            self.arrive(state, pc);
            self.flow.entered.insert(pc);
            self.goto(block, &[]);
        }
        // Marker alternatives add real native edges beyond the bytecode
        // analysis's Nop fallthrough. Missing type facts select canonical
        // guarded lowering; they do not make an entered block unreachable.
        if !self.flow.entered.contains(pc) {
            return false;
        }
        self.switch_to(block, self.flow.sealable.contains(pc));
        *state = self.entry_state(pc, count);
        self.keep_shared_proofs(state, pc);
        self.carry_typed_views(state, pc);
        self.seed_loop_shapes(state, pc);
        true
    }

    /// The number of instructions the builder has emitted so far (the census's marks).
    pub(super) fn emitted_insts(&self) -> usize {
        self.builder.func.dfg.num_insts()
    }
}
