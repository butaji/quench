use super::*;

#[path = "call_completion/held.rs"]
mod held;

#[path = "call_completion/numbers.rs"]
mod numbers;

impl Lowering<'_, '_> {
    /// The completion of a call that continues: the effects the callee may have, the result its summary types or its
    /// register holds, and the declared and observed types the result conforms to.
    pub(super) fn complete_call(
        &mut self,
        state: &mut State,
        pc: usize,
        site: quench_runtime::staged::Invocation,
        returns: Option<Type>,
        typed: Option<(Type, ir::Block)>,
    ) {
        state.call_effect();
        // A direct call whose callee's summary types its result (`call_results`): the facts assume that type after
        // the call. The helper's completion checks it on its own path; the native return already holds it.
        let typed = typed.map(|(ty, returned)| {
            (
                ty,
                self.typed_completion(state, pc, site.result, ty, returned),
            )
        });
        self.reload_property_arena();
        match typed {
            Some((ty, value)) => self.define_typed_result(state, site.result, value, ty),
            None => self.reload_result(state, site.result),
        }
        if let Some(ty) = returns {
            self.conform_declared_result(state, pc, site.result, ty);
        }
        // Any other call's result is checked once where the call completes, whichever path completed it.
        if typed.is_none()
            && let Some(ty) = self.inputs.observed.at(pc)
        {
            self.conform_declared_result(state, pc, site.result, ty);
        }
    }

    /// Whether a direct call's completion takes the result `ty` its callee's summary types without a test on the native
    /// return (`typed_completion`): the resumed point is a completion, and the fact is a Number or a tagged type the
    /// completion's test checks by its tag. An int32 keeps its test, as an integral double is a Number and not its tag.
    pub(super) fn typed_native_result(&self, pc: usize, ty: Type) -> bool {
        self.resumes_after(pc)
            && ty.object_shape().is_none()
            && ty != Type::DIRECT_OBJECT_FAMILY
            && (ty == Type::NUMBER
                || number_domains::target_representation(ty) == Representation::Tagged)
    }

    /// The native return's word in `returned` as the join takes it: a Float64 result is a number's known value.
    fn returned_join_value(&mut self, returned: ir::Block, float: bool) -> ir::Value {
        let word = self.builder.block_params(returned)[0];
        if float {
            emit_known_number(&mut self.builder, word)
        } else {
            word
        }
    }

    /// Joins a direct call's native return and its helper's completion, both continuing with the call's result in the
    /// representation `ty` takes. The native return's word is the callee's, which its summary types, so it is only
    /// decoded; the helper's completion tests the result on its own path, from a copy of the state. Continues in the join,
    /// whose parameter is the result's value.
    pub(super) fn typed_completion(
        &mut self,
        state: &State,
        pc: usize,
        result: Register,
        ty: Type,
        returned: ir::Block,
    ) -> ir::Value {
        let float = number_domains::target_representation(ty) == Representation::Float64;
        let join = self.builder.create_block();
        let param = self
            .builder
            .append_block_param(join, if float { types::F64 } else { types::I64 });
        let base = self.values.registers_base;
        let bits = self.raw_load(Lane::I64, regions::frame(), base, register_offset(result));
        let mut helper = state.clone();
        helper.call_effect();
        self.set_tagged(&mut helper, result, bits);
        self.conform_register(&mut helper, pc + 1, result, ty);
        let helper_value = if float {
            let variable = self.float_var(usize::from(result));
            self.builder.use_var(variable)
        } else {
            bits
        };
        self.goto(join, &[helper_value]);
        self.effects.reentries.push(returned);
        self.builder.switch_to_block(returned);
        let native = self.returned_join_value(returned, float);
        self.goto(join, &[native]);
        self.builder.switch_to_block(join);
        param
    }

    /// Defines a direct call's result `value` as its typed fact `ty` (`typed_completion`).
    pub(super) fn define_typed_result(
        &mut self,
        state: &mut State,
        result: Register,
        value: ir::Value,
        ty: Type,
    ) {
        let representation = number_domains::target_representation(ty);
        self.define(
            state,
            result,
            value,
            RegisterFact::definition(ty, representation),
        );
        state.proofs.homed.insert(usize::from(result));
    }

    /// The callee register's word, read once: the steps write nothing before a test runs.
    fn callee_word(&mut self, register: Register) -> ir::Value {
        self.raw_load(
            Lane::I64,
            regions::frame(),
            self.values.registers_base,
            register_offset(register),
        )
    }

    /// The call-out values every step of a call chain shares: the stop block, the leave site, the context
    /// and the registers base.
    fn call_out_values(&mut self) -> (ir::Block, Leave, ir::Value, ir::Value) {
        (
            self.call_out_stop(),
            self.leave_site(),
            self.values.context,
            self.values.registers_base,
        )
    }

    /// One call step of `site` at `record`: a direct call to `callee`, or the VM's call alone where `callee` is
    /// `None`. The step's miss is a cold block of its own, which its VM call fills (`CallFrame::call_helper`).
    fn call_step(
        &mut self,
        state: &mut State,
        site: quench_runtime::staged::Invocation,
        callee: Option<DirectSite<'_>>,
        (record, completed, missed, raised): (u32, ir::Block, ir::Block, ir::Block),
        (stop, leave, context, registers): (ir::Block, Leave, ir::Value, ir::Value),
    ) {
        use quench_runtime::staged::{CallOperation, Operation};
        let miss = cold_block(&mut self.builder);
        let call = CallSite {
            callee,
            record,
            context,
            registers,
            completed,
            returned: None,
            missed,
            raised,
            stop,
            leave,
            initializing: None,
        };
        self.step_with(
            state,
            frame::Edges::ValueGuarded { miss },
            Operation::Call(CallOperation::Site(site)),
            StepWith {
                site: Some(Site::Call(call)),
                ..StepWith::default()
            },
        );
    }
    /// A call of a register callee that one of `callees` may be (several direct candidates of the
    /// site): a chain of tests on the callee register, each leading to its candidate's direct call,
    /// and the last to a call by the VM alone. A test's candidate is the one its step guards again,
    /// which holds. Each step gets its own miss block, which its VM call fills (`CallFrame::call_helper`
    /// appends the call to the block it is given, so blocks are not shared). The steps share `completed`,
    /// `missed` and `raised`, and the chain ends at `completed`.
    // HAND-WRITTEN [Operation Call]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn polymorphic_call(
        &mut self,
        state: &mut State,
        site: quench_runtime::staged::Invocation,
        record: u32,
        register: Register,
        callees: &[&DirectCallee],
        (completed, missed, raised): (ir::Block, ir::Block, ir::Block),
    ) {
        let values = self.call_out_values();
        let word = self.callee_word(register);
        let tests: Vec<ir::Block> = callees
            .iter()
            .map(|_| self.builder.create_block())
            .collect();
        let fallback = self.builder.create_block();
        self.goto(tests[0], &[]);
        for (index, &callee) in callees.iter().enumerate() {
            self.builder.switch_to_block(tests[index]);
            let next = tests.get(index + 1).copied().unwrap_or(fallback);
            let targets = (record, completed, missed, raised);
            self.polymorphic_test(state, site, targets, values, word, callee, next);
        }
        // No candidate's identity: the VM's call alone, as a site with no direct entry makes it.
        self.builder.switch_to_block(fallback);
        self.call_step(
            state,
            site,
            None,
            (record, completed, missed, raised),
            values,
        );
    }

    /// One test of a polymorphic call's chain: the callee `word` against `callee`'s identity, which leads to
    /// `callee`'s direct call, and otherwise to `next`.
    fn polymorphic_test(
        &mut self,
        state: &mut State,
        site: quench_runtime::staged::Invocation,
        targets: (u32, ir::Block, ir::Block, ir::Block),
        values: (ir::Block, Leave, ir::Value, ir::Value),
        word: ir::Value,
        callee: &DirectCallee,
        next: ir::Block,
    ) {
        let arm = self.builder.create_block();
        let matched = self.raw_compare_imm(Relation::Equal, word, callee.callee.to_bits() as i64);
        self.branch_if(matched, (arm, &[]), (next, &[]));
        self.builder.switch_to_block(arm);
        self.call_step(
            state,
            site,
            Some(DirectSite::Owned(callee)),
            targets,
            values,
        );
    }

    /// A call of a register callee that the closed world proves is one of a closed set of functions (`arms`, an image's
    /// method read whose name the program stores each of them under): a chain of tests of the callee register against
    /// the identity each arm's record holds, each leading to that arm's direct call, and the last to the VM's call,
    /// which binds the record of the function it reaches (`rebind_ahead_call`). As `polymorphic_call`, with identities
    /// read from the records rather than known when the body compiles. The last arm's guard is the last test.
    // HAND-WRITTEN [Operation Call]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn closed_set_call(
        &mut self,
        state: &mut State,
        site: quench_runtime::staged::Invocation,
        record: u32,
        register: Register,
        arms: &[ProvenCall],
        (completed, missed, raised): (ir::Block, ir::Block, ir::Block),
    ) {
        let values = self.call_out_values();
        let word = self.callee_word(register);
        // A record is bound by the VM's call, which runs between this body's runs and inside its calls out: read it at each test.
        let record_flags = regions::flags(quench_runtime::staged::Region::EntryCell.mutable());
        if quench_runtime::trace::Channel::AotLanes.on() {
            self.trace_closed_set(record, arms);
        }
        let Some((&last, tested)) = arms.split_last() else {
            return;
        };
        let targets = (completed, missed, raised);
        for &arm in tested {
            self.closed_set_test(
                state,
                site,
                record,
                (word, record_flags),
                arm,
                targets,
                values,
            );
        }
        // The last arm's own identity guard is the chain's last test: its miss is the VM's call, which binds the record
        // of whichever function of the set it reaches (`rebind_ahead_call`), as a one-target call's miss does.
        self.call_step(
            state,
            site,
            Some(DirectSite::Proven(last)),
            (record, completed, missed, raised),
            values,
        );
    }

    /// One test of a closed-set call's chain: the callee `word` against `arm`'s identity, which leads to `arm`'s call
    /// (`Some(DirectSite::Proven(arm))`), and otherwise to the next test.
    fn closed_set_test(
        &mut self,
        state: &mut State,
        site: quench_runtime::staged::Invocation,
        record: u32,
        (word, record_flags): (ir::Value, ir::MemFlagsData),
        arm: ProvenCall,
        (completed, missed, raised): (ir::Block, ir::Block, ir::Block),
        values: (ir::Block, Leave, ir::Value, ir::Value),
    ) {
        let at = crate::symbol_words::symbol_address(&mut self.builder, arm.record.0, arm.record.1);
        let identity = self.raw_load(
            Lane::I64,
            record_flags,
            at,
            std::mem::offset_of!(quench_bjit::call_record::CallRecord, callee) as i32,
        );
        let matched = self.raw_compare(Relation::Equal, word, identity);
        let (taken, next) = (self.builder.create_block(), self.builder.create_block());
        self.branch_if(matched, (taken, &[]), (next, &[]));
        self.builder.switch_to_block(taken);
        self.call_step(
            state,
            site,
            Some(DirectSite::Proven(arm)),
            (record, completed, missed, raised),
            values,
        );
        self.builder.switch_to_block(next);
    }

    /// Prints the arms of a closed-set call at `record`, when the `AotLanes` trace channel is on.
    fn trace_closed_set(&self, record: u32, arms: &[ProvenCall]) {
        eprintln!(
            "aot-lanes: function {} closed-set call at record {record}: arms {:?}",
            self.inputs.function_id,
            arms.iter().map(|arm| arm.function).collect::<Vec<_>>()
        );
    }

    /// The activation completes with `register`, by the staged return (`Frame::ret`) at the
    /// record that completes it (`LaneExit::Returned`). Never falls through.
    // HAND-WRITTEN [Operation Return]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn return_register(
        &mut self,
        state: &mut State,
        record: u32,
        register: Register,
    ) -> bool {
        let site = Site::Return(ReturnSite {
            record,
            leave: self.leave_site(),
        });
        self.step_with(
            state,
            frame::Edges::Value,
            quench_runtime::staged::Operation::Return { source: register },
            StepWith {
                site: Some(site),
                ..StepWith::default()
            },
        );
        self.flow.finishes = true;
        false
    }

    /// The activation completes with `register`, which the record at `pc` names. Only a caller
    /// record can: an inlined callee's `Return` is the unit's move and jump.
    pub(super) fn complete(&mut self, state: &mut State, pc: usize, register: Register) -> bool {
        let Some(super::super::lane_unit::Origin::Caller(record)) =
            self.inputs.unit.origins.get(pc).copied()
        else {
            self.exit(state, pc as u32);
            return false;
        };
        self.effects.native += 1;
        self.return_register(state, record, register)
    }

    /// Stops with the activation's completion: `value` in the result word, `record` the
    /// record that completes it (`LANE_BODY_RETURNED`).
    pub(super) fn return_value(&mut self, record: u32, value: ir::Value) {
        self.flow.finishes = true;
        let leave = self.leave_site();
        ReturnSite { record, leave }.complete(&mut self.builder, self.values.payload, value);
    }

    /// Where this run's completion goes (`Leave`).
    pub(super) fn leave_site(&self) -> Leave {
        Leave {
            block: self.analysis.leave,
        }
    }

    /// Leaves with `status`, and with `word` as the result word where a run publishes one.
    pub(crate) fn leave_with(&mut self, status: ir::Value, word: Option<ir::Value>) {
        self.leave_site().with(&mut self.builder, status, word);
    }

    pub(super) fn continue_branch(
        &mut self,
        state: &mut State,
        pc: usize,
        target: usize,
        taken_block: ir::Block,
        fall_block: ir::Block,
    ) {
        let back = target <= pc && target == self.analysis.coverage.entry();
        self.effects.backedge |= back;
        let refinements = std::mem::take(&mut state.refinements);
        self.switch_to(taken_block, true);
        if back {
            self.count_trip();
        }
        let mut taken_state = state.clone();
        taken_state.narrow(quench_runtime::staged::Edge::Target, &refinements);
        self.continue_at(&mut taken_state, target);
        self.switch_to(fall_block, true);
        let mut fall_state = state.clone();
        fall_state.narrow(quench_runtime::staged::Edge::Following, &refinements);
        self.continue_at(&mut fall_state, pc + 1);
    }

    /// A family edge refines the value and existing SSA copies, not heap contents.
    pub(super) fn refine_object_family(&mut self, state: &mut State, bits: ir::Value) {
        let bits = self.builder.func.dfg.resolve_aliases(bits);
        for fact in &mut state.values {
            let TaggedView::Value(value) = fact.tagged else {
                continue;
            };
            if self.builder.func.dfg.resolve_aliases(value) == bits
                && !fact.value.ty.is_direct_object_family()
            {
                *fact = RegisterFact {
                    tagged: fact.tagged,
                    ..RegisterFact::definition(
                        fact.value
                            .ty
                            .direct_object_part()
                            .unwrap_or(Type::DIRECT_OBJECT_FAMILY),
                        Representation::Tagged,
                    )
                };
            }
        }
    }

    /// Move-only latches can carry the nullish test's direct-object proof to
    /// the next field receiver. These are guarded input contracts, including
    /// the first iteration, never assumptions about values stored in a field.
    pub(super) fn require_object_latches(
        &mut self,
        instructions: &[WideInstruction],
        leaders: &BitSet,
        loops: &[(usize, usize)],
    ) {
        for &(header, back) in loops {
            let Some(inputs) = self.object_latch_inputs(instructions, leaders, (header, back))
            else {
                continue;
            };
            for (pc, register) in inputs {
                self.analysis
                    .facts
                    .require(pc, register, Type::DIRECT_OBJECT_FAMILY);
            }
        }
    }

    /// Whether every input `(pc, register)` holds a direct object family type, or a supertype of it, at its PC.
    fn inputs_are_direct_objects(&self, inputs: &[(usize, Register)]) -> bool {
        inputs.iter().all(|&(pc, register)| {
            self.analysis
                .facts
                .at(pc)
                .and_then(|types| types.get(usize::from(register)))
                .is_some_and(|ty| {
                    ty.is_subtype(Type::DIRECT_OBJECT_FAMILY)
                        || Type::DIRECT_OBJECT_FAMILY.is_subtype(*ty)
                })
        })
    }

    /// The register of each input of the loop `(header, back)` whose nullish test's direct-object proof its latches carry
    /// to the field receiver, where the loop has that shape and every input is a direct object family type or a
    /// supertype of it.
    pub(super) fn object_latch_inputs(
        &self,
        instructions: &[WideInstruction],
        leaders: &BitSet,
        (header, back): (usize, usize),
    ) -> Option<smallvec::SmallVec<[(usize, Register); INLINE_LOOP_INPUTS]>> {
        let receiver = self.latch_receiver(instructions, (header, back))?;
        let (required, mut inputs, predicate) =
            latch_chain(instructions, leaders, (header, back), receiver);
        let pc = predicate?;
        let comparison =
            nullish_comparison(&self.inputs.program.constants, instructions[pc], |_| {
                Type::ANY
            })
            .filter(|comparison| {
                !comparison.strict
                    && comparison.negated
                    && instructions[pc].jump_target() as usize > back
            })?;
        let root = |register| move_root(instructions, leaders, (header, pc), register);
        if root(required) != root(comparison.source) {
            return None;
        }
        if !inputs.iter().any(|&(leader, _)| leader == pc + 1) {
            inputs.push((pc + 1, required));
        }
        self.inputs_are_direct_objects(&inputs).then_some(inputs)
    }

    /// The receiver register of the first read of the loop `(header, back)`, where it closes by a jump over no call
    /// marker and starts with a plain named read.
    // HAND-WRITTEN [Operation GetField; Operation Jump; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn latch_receiver(
        &self,
        instructions: &[WideInstruction],
        (header, back): (usize, usize),
    ) -> Option<Register> {
        if !matches!(
            crate::compiled::decoded(instructions[back]),
            Some(quench_runtime::staged::Operation::Jump)
        ) || self
            .inputs
            .unit
            .markers
            .iter()
            .any(|pc| (header..=back).contains(pc))
        {
            return None;
        }
        let first = instructions[header];
        if !matches!(
            crate::compiled::decoded(first),
            Some(quench_runtime::staged::Operation::GetField { .. })
        ) || first.result_flags() != 0
        {
            return None;
        }
        let Some(FieldLookup::Atom { base, .. }) = first.field_lookup() else {
            return None;
        };
        base.register_index()
    }

    /// Whether a loop definition of `register` of type `ty` makes it a candidate for an int32
    /// entry contract: the definition yields an int32, or the register held one at entry.
    pub(super) fn int32_candidate(&self, register: Register, ty: Type) -> bool {
        ty.is_int32()
            || self
                .inputs
                .int_entries
                .iter()
                .any(|(entry, _)| *entry == register)
    }

    /// An unchanged arm preserves a checked entry hypothesis. Every definition
    /// and backedge must preserve it too; failed hypotheses are removed before
    /// reanalysis so a dependent candidate cannot keep using their assumptions.
    pub(super) fn refine_inductive_inputs(
        &mut self,
        initial: &mut [Type],
        instructions: &[WideInstruction],
        boundaries: &BitSet,
        loops: &[(usize, usize)],
        own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    ) {
        let header = self.analysis.coverage.entry();
        let Some((_, back)) = loops
            .iter()
            .copied()
            .filter(|(start, _)| *start == header)
            .max_by_key(|(_, back)| *back)
        else {
            return;
        };
        // Alternative markers add edges beyond the bytecode Nop transfer.
        // Keep their canonical lowering until this analysis models those edges.
        if self.alternative_in_span(header, back) {
            return;
        }
        self.refine_int32(initial, instructions, boundaries, (header, back), own_shape);
        self.refine_numbers(initial, instructions, boundaries, (header, back), own_shape);
    }

    /// Whether an alternative marker lies in `header..=back`.
    fn alternative_in_span(&self, header: usize, back: usize) -> bool {
        self.inputs
            .unit
            .markers
            .iter()
            .zip(&self.inputs.unit.frames)
            .any(|(pc, frame)| (header..=back).contains(pc) && frame.alternative.is_some())
    }

    /// Refines the loop's facts with its int32 candidates, when they hold across the loop.
    fn refine_int32(
        &mut self,
        initial: &mut [Type],
        instructions: &[WideInstruction],
        boundaries: &BitSet,
        (header, back): (usize, usize),
        own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    ) {
        let candidates = self.int32_candidates(initial, instructions, boundaries, (header, back));
        if let Some(facts) = super::super::facts::inductive_int32(
            initial,
            candidates,
            header..=back,
            instructions,
            boundaries,
            &self.inputs.program.constants,
            &writes,
            own_shape,
            self.analysis.native_calls,
            &self.analysis.raises,
            self.inputs.observed,
        ) {
            self.analysis.facts = facts;
        }
    }

    /// Refines the loop's facts with its number candidates, when they hold across the loop.
    fn refine_numbers(
        &mut self,
        initial: &mut [Type],
        instructions: &[WideInstruction],
        boundaries: &BitSet,
        (header, back): (usize, usize),
        own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    ) {
        let numbers = self.number_candidates(initial, instructions, boundaries, (header, back));
        if !numbers.is_empty()
            && let Some(facts) = super::super::facts::inductive(
                initial,
                numbers,
                Type::NUMBER,
                header..=back,
                instructions,
                boundaries,
                &self.inputs.program.constants,
                &writes,
                own_shape,
                self.analysis.native_calls,
                &self.analysis.raises,
                self.inputs.observed,
            )
        {
            self.analysis.facts = facts;
        }
    }

    /// The loop-written caller registers a loop definition makes an int32 candidate for an entry contract (`int32_candidate`).
    pub(super) fn int32_candidates(
        &self,
        initial: &[Type],
        instructions: &[WideInstruction],
        boundaries: &BitSet,
        (header, back): (usize, usize),
    ) -> BitSet {
        let mut candidates: BitSet = BitSet::with_capacity(initial.len());
        self.analysis.facts.for_each_definition(
            instructions,
            boundaries,
            &self.inputs.program.constants,
            &writes,
            self.analysis.native_calls,
            header..=back,
            |pc, register, ty| {
                let index = usize::from(register);
                if (header..=back).contains(&pc)
                    && register < self.inputs.unit.caller_registers
                    && self.is_live(header, register)
                    && self.flow.written.contains(index)
                    && initial[index].is_any_or_number()
                    && self.int32_candidate(register, ty)
                {
                    candidates.insert(index);
                }
            },
        );
        candidates
    }

    /// The registers a loop never writes whose every use proves them Numbers, each a Number header
    /// contract: proved once on the entering edge, so the body holds it as a double and tests it no more.
    pub(super) fn number_inputs(
        &self,
        header: usize,
        back: usize,
        defined: &BitSet,
        candidates: &mut Vec<(
            super::super::facts::Contract,
            std::ops::RangeInclusive<usize>,
        )>,
    ) {
        let Some(types) = self.analysis.facts.at(header) else {
            return;
        };
        for instruction in &self.inputs.unit.instructions[header..=back] {
            for register in super::super::facts::proves_numbers(
                *instruction,
                types.len(),
                &self.inputs.program.constants,
                &writes,
                self.analysis.native_calls,
            ) {
                let index = usize::from(register);
                let contract = (header, register, Type::NUMBER);
                if !defined.contains(index)
                    && !types[index].is_subtype(Type::NUMBER)
                    && self.is_live(header, register)
                    && !candidates.iter().any(|(known, _)| *known == contract)
                {
                    candidates.push((contract, header..=back));
                }
            }
        }
    }

    /// An inner loop's counters and indices carried as int32s: a register its header joins as
    /// a Number (an index computed before the loop, say) while every definition in the loop
    /// yields an int32 takes an int32 header contract. The edge entering the loop proves it
    /// once (`conform`), instead of each use re-proving an exact int32 of a double.
    pub(super) fn refine_loop_inputs(
        &mut self,
        entry: usize,
        initial: &[Type],
        instructions: &[WideInstruction],
        boundaries: &BitSet,
        loops: &[(usize, usize)],
        own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    ) {
        let mut candidates = Vec::new();
        for &(header, back) in loops
            .iter()
            .filter(|(header, _)| *header != self.analysis.coverage.entry())
        {
            self.loop_contracts(header, back, instructions, &mut candidates);
        }
        if let Some(facts) = super::super::facts::loop_int32(
            entry,
            initial,
            candidates,
            instructions,
            boundaries,
            &self.inputs.program.constants,
            &writes,
            own_shape,
            self.analysis.native_calls,
            &self.analysis.raises,
            self.inputs.observed,
        ) {
            self.analysis.facts = facts;
        }
    }

    /// The int32 contracts of the loop from `header` to `back`: its header's live number registers the
    /// body defines, then the number inputs its body defines (`number_inputs`). None where the facts have no
    /// header row.
    fn loop_contracts(
        &self,
        header: usize,
        back: usize,
        instructions: &[WideInstruction],
        candidates: &mut Vec<(
            super::super::facts::Contract,
            std::ops::RangeInclusive<usize>,
        )>,
    ) {
        let Some(types) = self.analysis.facts.at(header) else {
            return;
        };
        let mut defined: BitSet = BitSet::with_capacity(types.len());
        for instruction in &instructions[header..=back] {
            for register in writes(*instruction) {
                defined.insert(usize::from(register));
            }
        }
        for (index, ty) in types.iter().enumerate() {
            if *ty == Type::NUMBER
                && defined.contains(index)
                && self.is_live(header, index as Register)
            {
                candidates.push(((header, index as Register, Type::INT32), header..=back));
            }
        }
        self.number_inputs(header, back, &defined, candidates);
    }

    /// The type already proved for an operand at a use. Feedback is not enough:
    /// an admitted field read carries its actual loop-entry contract, even when
    /// the general analysis has no field feedback (as in linked AOT).
    pub(super) fn int32_operand_at(
        &self,
        pc: usize,
        operand: Operand,
        boundaries: &BitSet,
    ) -> bool {
        if super::super::facts::operand_type(&self.inputs.program.constants, operand, |_| Type::ANY)
            .is_int32()
        {
            return true;
        }
        let Some(register) = operand.register_index() else {
            return false;
        };
        if self
            .analysis
            .facts
            .before(
                pc,
                register,
                &self.inputs.unit.instructions,
                boundaries,
                &self.inputs.program.constants,
                &writes,
                self.analysis.native_calls,
            )
            .is_int32()
        {
            return true;
        }
        self.int32_through_copies(pc, register, boundaries)
    }

    /// Whether `register`, read at `pc`, is a copy of a hoisted int32 read: the walk back through the copies
    /// before `pc` ends at the instruction that defines the hoisted register.
    fn int32_through_copies(&self, pc: usize, mut register: Register, boundaries: &BitSet) -> bool {
        for at in (0..pc).rev() {
            if boundaries.contains(at + 1) || self.inputs.unit.markers.contains(&at) {
                return false;
            }
            let instruction = self.inputs.unit.instructions[at];
            if instruction.op().control_flow_layout() != ControlFlowLayout::Fallthrough {
                return false;
            }
            match before_copy(instruction, register) {
                Some(source) => register = source,
                None => {
                    return instruction.defined_register() == Some(register)
                        && self
                            .hoists
                            .hoisted
                            .get(&at)
                            .is_some_and(|read| read.ty == Type::INT32);
                }
            }
        }
        false
    }

    /// Whether the capture `instruction` reads held an int32 when this body compiled, so its
    /// entry guard takes the checked integer view (a guess the guard checks, as for `int_entries`).
    pub(super) fn capture_observed_int(&self, instruction: WideInstruction) -> bool {
        instruction.capture_depth() == 0
            && self.inputs.int_captures.contains(
                &quench_runtime::bytecode::ImmediateLayout::capture_slot(instruction.imm()),
            )
    }

    /// A capture may choose the same checked integer view as a bitwise use, or
    /// as the already-proved integer on the other side of a Number relation.
    /// This selects an entry guard; it does not prove the capture's type.
    // HAND-WRITTEN [Operation Move]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn capture_int32_use(&self, pc: usize, boundaries: &BitSet) -> bool {
        let mut aliases: BitSet = BitSet::with_capacity(usize::from(self.inputs.unit.registers));
        aliases.insert(usize::from(
            self.inputs.unit.instructions[pc].result_register(),
        ));
        for at in pc + 1..self.inputs.unit.instructions.len() {
            if boundaries.contains(at) || self.inputs.unit.markers.contains(&at) {
                break;
            }
            let instruction = self.inputs.unit.instructions[at];
            if self.int32_use_at(at, instruction, &aliases, boundaries) {
                return true;
            }
            if instruction.op().control_flow_layout() != ControlFlowLayout::Fallthrough {
                break;
            }
            let copied = matches!(
                super::super::decoded(instruction),
                Some(quench_runtime::staged::Operation::Move { .. })
            ) && aliases.contains(usize::from(instruction.register_b()));
            for register in writes(instruction) {
                aliases.remove(usize::from(register));
            }
            if copied {
                aliases.insert(usize::from(instruction.result_register()));
            }
            if aliases.is_empty() {
                break;
            }
        }
        false
    }

    /// Whether `instruction` at `at` uses a register of `aliases`, the capture's copies, in a bitwise operation or against an
    /// operand already proved an int32 in a Number relation.
    pub(super) fn int32_use_at(
        &self,
        at: usize,
        instruction: WideInstruction,
        aliases: &BitSet,
        boundaries: &BitSet,
    ) -> bool {
        let Some(operator) = numbers::int32_operator(instruction) else {
            return false;
        };
        let operands = [instruction.operand_b(), instruction.operand_c()];
        let captured = |operand: Operand| {
            operand
                .register_index()
                .is_some_and(|register| aliases.contains(usize::from(register)))
        };
        operands.iter().copied().any(captured)
            && (super::super::operations::NumberBitwise::from_operator(operator).is_some()
                || (super::super::operations::NumberRelation::from_operator(operator).is_some()
                    && operands
                        .iter()
                        .copied()
                        .enumerate()
                        .any(|(index, operand)| {
                            captured(operand)
                                && self.int32_operand_at(at, operands[1 - index], boundaries)
                        })))
    }

    /// Whether an enclosing loop's entry hoisted the capture read at `pc` already (its body holds
    /// this loop's, so the read is invariant there too): reading it again at each entry here would
    /// be a helper call inside the outer loop, spilling every value live across it.
    // HAND-WRITTEN [Operation LoadCapture]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn hoisted_by_enclosing_loop(&self, pc: usize, owner: Option<Register>) -> bool {
        owner.is_none()
            && matches!(
                crate::compiled::performed(&self.inputs.unit.instructions[pc]),
                Some(quench_runtime::staged::Operation::LoadCapture { .. })
            )
            && self.hoists.hoisted.contains_key(&pc)
    }

    /// The hoisted read of the callee an inlined capture read belongs to, where it is the callee
    /// the frame's call binds: `Ok(None)` for a caller's own read, `Err` where the read is not
    /// admitted (its loop then reads it where it runs).
    pub(super) fn admitted_callee_read(
        &mut self,
        state: &mut State,
        pc: usize,
        reads: &[InvariantRead],
        boundaries: &BitSet,
        exit: ir::Block,
        held: Option<Register>,
    ) -> Result<Option<ir::Value>, ()> {
        let super::super::lane_unit::Origin::Inlined { frame, .. } = self.inputs.unit.origins[pc]
        else {
            return Ok(None);
        };
        if let Some(register) = held {
            return Ok(Some(self.held_callee(state, register, frame, exit)));
        }
        let read = invariant_callee_read(
            self.inputs.unit,
            reads.iter().map(|read| read.pc),
            frame,
            boundaries,
        )
        .and_then(|read| self.hoists.hoisted.get(&read).copied())
        .ok_or(())?;
        let admitted = self.callee_admits(read.ty, frame);
        if admitted {
            Ok(Some(self.builder.use_var(read.value)))
        } else {
            Err(())
        }
    }

    /// The loop's invariant captures and fields, read once on its entry edge.
    pub(super) fn hoist_reads(&mut self, state: &mut State, header: usize) {
        let Some(reads) = self.hoists.hoists.get(&header).cloned() else {
            return;
        };
        let boundaries = leaders(&self.inputs.unit.instructions);
        for read in reads.iter().copied() {
            self.hoist_read(state, header, read, &reads, &boundaries);
        }
    }
}
