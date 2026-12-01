use super::*;

impl Lowering<'_, '_> {
    /// `step` with what the operation's frame needs beyond its edges (`StepWith`).
    pub(super) fn step_with(
        &mut self,
        state: &mut State,
        edges: frame::Edges,
        operation: quench_runtime::staged::Operation<ir::Value, EmitProof>,
        StepWith {
            access,
            sites,
            site,
        }: StepWith<'_>,
    ) -> quench_runtime::staged::Step<ir::Value, ()> {
        let locals = !self.analysis.completion.numeric();
        let makes_environment = operation.makes_environment();
        let property_values = access
            .and_then(|_| self.flow.entry.as_ref())
            .map(|entry| self.builder.use_var(entry.receiver.properties));
        let gate = access.map(|_| self.values.payload);
        let mut stage = Emit {
            builder: &mut self.builder,
            property_values,
            gate,
            payload: Some(self.values.payload),
        };
        let fields = access.map(|(plans, held)| FieldFacts {
            plans,
            entry: self.flow.entry.as_ref(),
            native_calls: self.analysis.native_calls,
            held,
            stable: StableHold {
                holders: &mut self.effects.stable.holders,
                shapes: &mut self.effects.stable.shapes,
                views: &mut self.effects.stable.views,
                loops: &self.effects.stable.stable_loops,
                online: self.inputs.vm.online,
                at: self.flow.at,
            },
        });
        let mut frame = EmitFrame {
            registers: &mut self.values.registers,
            written: &mut self.flow.written,
            state,
            edges,
            constants: &self.inputs.program.constants,
            this: self.flow.entry.as_ref().map(|entry| entry.this),
            payload: self.values.payload,
            helpers: self.inputs.helpers,
            locals,
            polls: &mut self.effects.polls,
            roots: &mut self.effects.stable.roots,
            number_returns: &mut self.effects.number_returns,
            fields,
            call_out: sites.call_out,
            capture: sites.capture,
            html_dda: self.inputs.vm.html_dda,
            tiers: self.inputs.vm.tiers,
            prototype: sites.prototype,
            table_entry: self.flow.entry.as_ref(),
            held: self.flow.held_view.take(),
            hole_leaves: std::mem::take(&mut self.flow.hole_leaves),
            arrays_fixed: self.loops.arrays_fixed,
            site,
            proven_arguments: Default::default(),
            rebinds: Default::default(),
            this_trust: (self.inputs.vm.this_trusted && self.inputs.vm.online.is_some())
                .then_some(&mut self.effects.stable.this_trust),
        };
        super::super::record_boxed_numbers();
        let step = quench_runtime::staged::step_apart(&mut stage, &mut frame, operation);
        // A Number the step boxed (a raw-double slot's read) reads back as the word it boxed.
        for (bits, number) in super::super::take_boxed_numbers() {
            let bits = self.builder.func.dfg.resolve_aliases(bits);
            state.proofs.note_number(bits, number);
        }
        debug_assert!(
            !matches!(step, quench_runtime::staged::Step::Unresolved),
            "the lane specializer decides every truthiness"
        );
        // A step that ends in a branch makes no environment: only a closure's allocation, a value step, does.
        if makes_environment
            && matches!(
                edges,
                frame::Edges::Value | frame::Edges::ValueGuarded { .. }
            )
        {
            self.reload_environment();
        }
        step
    }

    /// Whether a literal's allocation lowers here: plain, or the one that returns its value
    /// from a caller record, which completes the activation (`literal_done`).
    pub(super) fn literal_completes(&self, instruction: WideInstruction, pc: usize) -> bool {
        self.analysis.completion.status_and_pc()
            && (instruction.result_flags() == 0
                || (instruction.returns_from_frame()
                    && matches!(
                        self.inputs.unit.origins.get(pc),
                        Some(super::super::lane_unit::Origin::Caller(_))
                    )))
    }

    /// A literal's allocation ran: a returning one completes its activation with the result.
    pub(super) fn literal_done(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> bool {
        let Some(super::super::lane_unit::Origin::Caller(record)) = self
            .inputs
            .unit
            .origins
            .get(pc)
            .copied()
            .filter(|_| instruction.returns_from_frame())
        else {
            return true;
        };
        let value = self.tagged(state, instruction.result_register());
        self.return_value(record, value);
        false
    }

    pub(super) fn typeof_index(
        &mut self,
        state: &mut State,
        _pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        let source = instruction.register_b();
        let ty = state.values[usize::from(source)].value.ty;
        let known = [
            quench_runtime::ValueType::Number,
            quench_runtime::ValueType::Boolean,
            quench_runtime::ValueType::Null,
            quench_runtime::ValueType::Undefined,
            quench_runtime::ValueType::String,
            quench_runtime::ValueType::BigInt,
            quench_runtime::ValueType::Symbol,
        ]
        .into_iter()
        .find(|kind| ty != Type::NEVER && ty.is_subtype(Type::language(*kind)));
        let Some(kind) = known else {
            // A value of no one known kind: the VM names it, a heap value by its cell (`typeof_index_in_lane`).
            // The staged row's heap arm needs a frame that proves a cell's kind, which this one does not.
            let bits = self.tagged(state, source);
            let index = self.helper_call(LaneHelper::TypeofIndex, &[bits]);
            let int = self.raw_unary(Unary::Narrow(Lane::I32), index);
            self.define(
                state,
                instruction.result_register(),
                int,
                RegisterFact::definition(Type::INT32, Representation::Int32),
            );
            return Some(true);
        };
        let index = quench_runtime::bytecode::typeof_name_index(
            quench_runtime::vm::coercion::typeof_text(kind),
        )
        .expect("a language typeof name");
        let int = self.raw_const(Lane::I32, i64::try_from(index).expect("index fits i64"));
        self.define(
            state,
            instruction.result_register(),
            int,
            RegisterFact::definition(Type::INT32, Representation::Int32),
        );
        Some(true)
    }

    /// `value instanceof constructor` by the VM's steady case (`Vm::steady_instanceof`), which
    /// calls nothing; a case only the full algorithm decides leaves at the test.
    pub(super) fn instance_of(
        &mut self,
        state: &mut State,
        pc: u32,
        value: Operand,
        constructor: Operand,
    ) -> Option<ir::Value> {
        let exit = self.guard_exit(state, pc);
        let (value, constructor) = (
            self.operand_tagged(state, value)?,
            self.operand_tagged(state, constructor)?,
        );
        let holds = self.helper_call(LaneHelper::InstanceOf, &[value, constructor]);
        let decided =
            self.raw_compare_imm(Relation::NotEqual, holds, Value::DELETED.to_bits() as i64);
        emit_js_guard(&mut self.builder, decided, exit);
        Some(self.raw_unary(Unary::Narrow(Lane::I8), holds))
    }

    /// A relation the `Decide` helper answers by the interpreter's rule (`lane_decision`): its
    /// boolean, or a leave at the test where only the full step decides.
    pub(super) fn decided_relation(
        &mut self,
        state: &mut State,
        pc: u32,
        operator: u32,
        left: Operand,
        right: Operand,
    ) -> Option<ir::Value> {
        let exit = self.guard_exit(state, pc);
        let (left, right) = (
            self.operand_tagged(state, left)?,
            self.operand_tagged(state, right)?,
        );
        // A relational operator of operands no fact types (a field's value, a call's result): two
        // int-tagged words compare as int32 in place, as the interpreter's integer path does
        // (`operations::integer_binary`); any other pair is the helper's.
        let Some(relation) = super::super::operations::NumberRelation::from_operator(operator)
        else {
            return Some(self.decided_words(left, right, operator, exit));
        };
        let (left_int, right_int) = (
            is_int_tagged(&mut self.builder, left),
            is_int_tagged(&mut self.builder, right),
        );
        let ints = self.raw_binary(Binary::And, left_int, right_int);
        let (int_block, other, join) = (
            self.builder.create_block(),
            self.builder.create_block(),
            self.builder.create_block(),
        );
        let holds = self.builder.append_block_param(join, types::I8);
        self.branch_if(ints, (int_block, &[]), (other, &[]));
        self.builder.switch_to_block(int_block);
        let (left_bits, right_bits) = (
            self.raw_unary(Unary::Narrow(Lane::I32), left),
            self.raw_unary(Unary::Narrow(Lane::I32), right),
        );
        let int_holds = quench_runtime::staged::number_machine::number_relation(
            &mut super::super::object_slots::emit(&mut self.builder),
            relation,
            left_bits,
            right_bits,
            NumberRelationDomain::Int32,
        );
        self.goto(join, &[int_holds]);
        self.builder.switch_to_block(other);
        let decided = self.decided_words(left, right, operator, exit);
        self.goto(join, &[decided]);
        self.builder.switch_to_block(join);
        Some(holds)
    }

    /// The `Decide` helper's Boolean of `left operator right`, leaving at `exit` where only the
    /// full algorithm decides it (`comparison_decision`).
    pub(super) fn decided_words(
        &mut self,
        left: ir::Value,
        right: ir::Value,
        operator: u32,
        exit: ir::Block,
    ) -> ir::Value {
        let operator = self.raw_const(Lane::I64, i64::from(operator));
        let holds = self.helper_call(LaneHelper::Decide, &[left, right, operator]);
        let decided =
            self.raw_compare_imm(Relation::NotEqual, holds, Value::DELETED.to_bits() as i64);
        emit_js_guard(&mut self.builder, decided, exit);
        self.raw_unary(Unary::Narrow(Lane::I8), holds)
    }

    /// `number === other` where `number` is a Number: equal only where `other` is a Number too
    /// and the two compare equal as Numbers; nothing leaves.
    pub(super) fn number_strict_equality(
        &mut self,
        state: &mut State,
        pc: u32,
        number: Operand,
        other: Operand,
    ) -> Option<ir::Value> {
        let exit = self.guard_exit(state, pc);
        let number = self.operand_number(state, number, exit)?;
        let bits = self.operand_tagged(state, other)?;
        Some(quench_runtime::staged::number_strict_equal(
            &mut emit(&mut self.builder),
            number,
            bits,
        ))
    }

    /// `===` or `==` of two operands: a strict pair of strings the loop holds compares their held
    /// facts (`held_strings_equal`), and any other pair is decided by `equality_words`.
    pub(super) fn equality(
        &mut self,
        state: &mut State,
        pc: u32,
        left: Operand,
        right: Operand,
        strict: bool,
    ) -> Option<ir::Value> {
        let Some(pair) = self.held_pair(pc as usize, left, right, strict) else {
            return self.equality_words(state, pc, left, right, strict);
        };
        let bits = [
            self.operand_tagged(state, left)?,
            self.operand_tagged(state, right)?,
        ];
        Some(self.held_strings_equal(pair, bits))
    }

    /// `Vm::strict_equal` (`strict`) or `==` of two tagged operands, by the staged equality row's
    /// word decision (`staged::equality_decided`). A pair its words leave: loosely, a leave at `pc`;
    /// strictly, two heap values compare by contents where they are strings or legacy cells
    /// (BigInts) of one family (`strict_equal_cells_in_lane`), and are unequal otherwise.
    pub(super) fn equality_words(
        &mut self,
        state: &mut State,
        pc: u32,
        left: Operand,
        right: Operand,
        strict: bool,
    ) -> Option<ir::Value> {
        let exit = self.guard_exit(state, pc);
        let (left, right) = (
            self.operand_tagged(state, left)?,
            self.operand_tagged(state, right)?,
        );
        let (decided, equal) = quench_runtime::staged::equality_decided(
            &mut emit(&mut self.builder),
            [left, right],
            strict,
        );
        if !strict {
            emit_js_guard(&mut self.builder, decided, exit);
            return Some(equal);
        }
        let [open, cells, compare, join] = std::array::from_fn(|_| self.builder.create_block());
        let joined = self.builder.append_block_param(join, types::I8);
        self.builder.set_cold_block(open);
        self.branch_if(decided, (join, &[equal]), (open, &[]));
        self.builder.switch_to_block(open);
        // The open pair's contents decide it (`content_pair`); two short strings by their records' words, any other the VM's.
        let compared = quench_runtime::staged::string_length::content_pair(
            &mut emit(&mut self.builder),
            [left, right],
        );
        let unequal = self.raw_const(Lane::I8, 0);
        self.branch_if(compared, (cells, &[]), (join, &[unequal]));
        self.builder.switch_to_block(cells);
        let base = emit_js_payload_word(
            &mut self.builder,
            self.values.payload,
            std::mem::offset_of!(JsStepDispatch, head.string_record_base),
        );
        let same_text = quench_runtime::staged::string_length::short_strings_equal(
            &mut emit(&mut self.builder),
            base,
            [left, right],
            compare,
        )
        .expect("the emit stage continues past its guards");
        self.goto(join, &[same_text]);
        self.builder.switch_to_block(compare);
        let result = self.helper_call(LaneHelper::StrictEqual, &[left, right]);
        let cells_equal = self.raw_unary(Unary::Narrow(Lane::I8), result);
        self.goto(join, &[cells_equal]);
        self.builder.switch_to_block(join);
        Some(joined)
    }

    pub(super) fn number_relation(
        &mut self,
        state: &mut State,
        pc: u32,
        operator: u32,
        left: Operand,
        right: Operand,
    ) -> Option<ir::Value> {
        let relation = super::super::operations::NumberRelation::from_operator(operator)?;
        if !self.operand_supported(left)
            || !self.operand_supported(right)
            || !self.numbers_supported(left, right)
        {
            return None;
        }
        let exit = self.guard_exit(state, pc);
        if let Some(domain) = self.number_domain(state, left, right) {
            return Some(self.number_relation_step(state, exit, relation, left, right, domain));
        }
        // Operands only their tags type compare as int32 where both tags say so, else as
        // Numbers; neither path proves a fact the other does not.
        let (left, right) = (
            self.operand_tagged(state, left)?,
            self.operand_tagged(state, right)?,
        );
        let (left_int, right_int) = (
            is_int_tagged(&mut self.builder, left),
            is_int_tagged(&mut self.builder, right),
        );
        let ints = self.raw_binary(Binary::And, left_int, right_int);
        let (int_block, number_block, join) = (
            self.builder.create_block(),
            self.builder.create_block(),
            self.builder.create_block(),
        );
        let holds = self.builder.append_block_param(join, types::I8);
        self.branch_if(ints, (int_block, &[]), (number_block, &[]));
        self.builder.switch_to_block(int_block);
        let (left_bits, right_bits) = (
            self.raw_unary(Unary::Narrow(Lane::I32), left),
            self.raw_unary(Unary::Narrow(Lane::I32), right),
        );
        let relation = super::super::operations::NumberRelation::from_operator(operator)?;
        let int_holds = quench_runtime::staged::number_machine::number_relation(
            &mut super::super::object_slots::emit(&mut self.builder),
            relation,
            left_bits,
            right_bits,
            NumberRelationDomain::Int32,
        );
        self.goto(join, &[int_holds]);
        self.builder.switch_to_block(number_block);
        let left = frame::number_word(&mut self.builder, state, left, exit);
        let right = frame::number_word(&mut self.builder, state, right, exit);
        let number_holds = quench_runtime::staged::number_machine::number_relation(
            &mut super::super::object_slots::emit(&mut self.builder),
            relation,
            left,
            right,
            NumberRelationDomain::Float64,
        );
        self.goto(join, &[number_holds]);
        self.builder.switch_to_block(join);
        Some(holds)
    }

    /// A Number relation of `domain`, whose operands its staged step proves.
    pub(super) fn number_relation_step(
        &mut self,
        state: &mut State,
        miss: ir::Block,
        relation: super::super::operations::NumberRelation,
        left: Operand,
        right: Operand,
        domain: quench_runtime::staged::Domain,
    ) -> ir::Value {
        let operation = quench_runtime::staged::Operation::Number(
            quench_runtime::staged::NumberOperation::Relation {
                left,
                right,
                relation,
                domain,
            },
        );
        match self.step(state, frame::Edges::ValueGuarded { miss }, operation) {
            quench_runtime::staged::Step::Value(value) => value,
            _ => unreachable!("a relation produces a predicate"),
        }
    }

    /// `source`'s value into `destination`, with every fact proved of it.
    pub(super) fn copy(
        &mut self,
        state: &mut State,
        destination: Register,
        source: Register,
    ) -> ir::Value {
        frame::register_copy(
            &mut self.builder,
            &mut self.values.registers,
            &mut self.flow.written,
            state,
            destination,
            source,
        )
    }

    /// The inlined call's receiver admitted where no dominating proof covers it: the body's own
    /// receiver recovery, a guard leaving at `exit`, but for a restartable numeric callee.
    pub(super) fn guard_inlined_receiver(
        &mut self,
        state: &mut State,
        frame: usize,
        exit: ir::Block,
    ) {
        let inlined = self.inputs.unit.frames[frame];
        let receiver = self.tagged(state, inlined.receiver);
        // A numeric body has no entry facts: only a dominating proof admits its receiver.
        let entry = self.flow.entry.as_ref();
        let admitted = entry.is_some_and(|entry| entry.call_receivers.contains(frame))
            || state.proofs.headers[usize::from(inlined.receiver)].is_some()
            || entry.is_some_and(|entry| {
                entry.records[usize::from(inlined.receiver)].is_some()
                    || (state.proofs.receivers.contains(&inlined.receiver)
                        && entry.records[state.values.len()].is_some())
            });
        let callee = self
            .inputs
            .program
            .function(inlined.target.function as usize);
        let numeric = inlined.recovery == super::super::lane_unit::CallRecovery::RestartCall
            && restartable_numeric_function(self.inputs.program, callee, callee.instructions());
        if !admitted && !numeric {
            let admitted = self.receiver_recovery(receiver, ReceiverRecovery::for_body(callee));
            emit_js_guard(&mut self.builder, admitted, exit);
        }
    }

    /// Admits the callee register `callee_index` at the type `ty` its entry check proves.
    fn admit_callee_type(
        state: &mut State,
        callee_index: usize,
        ty: quench_runtime::typed_ir::Type,
    ) {
        state.values[callee_index] = RegisterFact::admit(Fact {
            ty,
            representation: Representation::Tagged,
            binding: BindingTime::Location,
            proof: Proof::EntryGuard,
            projection: Projection::Exact,
        })
        .expect("an admitted callee and its dominating check");
    }

    /// The call marker of inlined `frame` (`lane_unit::unit`): its callee is the function
    /// the call's site linked (an identity, compared) or a closure of the statically bound
    /// function (admitted by the VM's binding rule), and its receiver a direct object, which
    /// a plain call binds as `this`; a callee other than this frame's goes to the next
    /// alternative, and anything else leaves at the call, before its effects. The callee's
    /// parameters take the call's arguments and its other registers `undefined`, as its
    /// activation would (`push_passed_in_lane`).
    pub(super) fn inline_call(&mut self, state: &mut State, pc: usize, frame: usize) -> bool {
        let inlined = self.inputs.unit.frames[frame];
        let exit = self.guard_exit(state, pc as u32);
        // An OSR region's callee comes from the entry snapshot: the caller's read is
        // resolved at compile time and dropped, and its register is reused by the loop.
        let callee = match inlined.callee_entry_word {
            Some(word) => self.loop_entry_word(word),
            None => self.tagged(state, inlined.callee_register),
        };
        let callee_index = usize::from(inlined.callee_register);
        let (same, proved) = self.callee_binding(state, (frame, exit), callee);
        if let Some(same) = same {
            self.branch_on_callee(state, inlined.alternative, same, exit);
        }
        if let Some(ty) = proved {
            Self::admit_callee_type(state, callee_index, ty);
        }
        // A forwarded call is the call of the function it forwards to while its native is the one seen.
        if let Some((register, through)) = inlined.function_call {
            let native = self.tagged(state, register);
            let seen = self.is_identity(native, through);
            emit_js_guard(&mut self.builder, seen, exit);
        }
        self.guard_inlined_receiver(state, frame, exit);
        self.bind_inlined_registers(state, inlined);
        true
    }

    /// The test that `callee` is the one the inlined call of `frame` binds, which `None` where a dominating proof needs
    /// none, and the type the callee holds where it passes.
    pub(super) fn callee_binding(
        &mut self,
        state: &mut State,
        (frame, exit): (usize, ir::Block),
        callee: ir::Value,
    ) -> (Option<ir::Value>, Option<Type>) {
        let inlined = self.inputs.unit.frames[frame];
        let callee_index = usize::from(inlined.callee_register);
        match inlined.target.callee {
            // A dominating proof of the identity needs no compare.
            CalleeBinding::Identity(identity)
            | CalleeBinding::Forwarded {
                callee: identity, ..
            } if state.values[callee_index].value.ty.function_identity() == Some(identity)
                || self
                    .flow
                    .entry
                    .as_ref()
                    .is_some_and(|entry| entry.calls.contains(frame)) =>
            {
                (None, Type::function(identity))
            }
            CalleeBinding::Identity(identity)
            | CalleeBinding::Forwarded {
                callee: identity, ..
            } => (
                Some(self.is_identity(callee, identity)),
                Type::function(identity),
            ),
            CalleeBinding::Function => (
                if state.values[callee_index].value.ty.body_index() == Some(inlined.target.function)
                    || self
                        .flow
                        .entry
                        .as_ref()
                        .is_some_and(|entry| entry.calls.contains(frame))
                    || self.closed_call(state, exit, frame)
                {
                    None
                } else {
                    Some(self.function_binding(callee, inlined.target.function))
                },
                Some(Type::function_body(inlined.target.function)),
            ),
        }
    }

    /// Branches on `same`, the callee test of an inlined call: to its next alternative where the call has one, else a miss through `exit`.
    pub(super) fn branch_on_callee(
        &mut self,
        state: &State,
        alternative: Option<usize>,
        same: ir::Value,
        exit: ir::Block,
    ) {
        match alternative {
            Some(next) => {
                let (matched, other) = (self.builder.create_block(), self.builder.create_block());
                self.branch_if(same, (matched, &[]), (other, &[]));
                self.builder.switch_to_block(other);
                let mut other_state = state.clone();
                self.continue_at(&mut other_state, next);
                self.builder.switch_to_block(matched);
            }
            None => emit_js_guard(&mut self.builder, same, exit),
        }
    }

    /// The callee's registers an inlined call's activation binds: its parameters take the call's arguments and its other
    /// registers `undefined`.
    pub(super) fn bind_inlined_registers(
        &mut self,
        state: &mut State,
        inlined: super::super::lane_unit::InlinedCall,
    ) {
        let callee = self
            .inputs
            .program
            .function(inlined.target.function as usize);
        for register in 0..inlined.registers {
            let destination = inlined.base + register;
            let undefined = self.raw_const(Lane::I64, Value::UNDEFINED.to_bits() as i64);
            self.set_tagged(state, destination, undefined);
        }
        for (destination, source) in inlined.passed_registers(callee) {
            self.copy(state, destination, source);
        }
    }

    /// Nullish receivers need no boxing only when the body ignores `this`.
    /// All other primitives retain interpreter recovery's boxing semantics.
    pub(super) fn receiver_recovery(
        &mut self,
        receiver: ir::Value,
        recovery: ReceiverRecovery,
    ) -> ir::Value {
        let object = quench_runtime::staged::value::is_direct_object(
            &mut super::super::object_slots::emit(&mut self.builder),
            receiver,
        );
        match recovery {
            ReceiverRecovery::Object => object,
            ReceiverRecovery::ObjectOrNullish => {
                let undefined = self.raw_compare_imm(
                    Relation::Equal,
                    receiver,
                    Value::UNDEFINED.to_bits() as i64,
                );
                let null =
                    self.raw_compare_imm(Relation::Equal, receiver, Value::NULL.to_bits() as i64);
                let nullish = self.raw_binary(Binary::Or, undefined, null);
                self.raw_binary(Binary::Or, object, nullish)
            }
        }
    }

    /// A call or a construction the body does not inline, by the staged call (`staged::invoke`):
    /// the body's registers written back, then a direct call of a compiled callee or the VM's
    /// call; its completion continues, a leave in the callee stops the body, and a miss leaves
    /// at `pc`. The callee may allocate, which may move the property arena, whose base and
    /// length the body reloads.
    pub(super) fn call(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> bool {
        let Some((record, site)) = self.call_site(state, pc, instruction) else {
            return false;
        };
        let blocks = self.open_call(state, pc, record);
        let callees = direct_callees(self.inputs.direct, pc);
        let arms = proven_arms(self.inputs.vm, pc, site);
        let returns = self.declared_call_result(&callees, site);
        let typed = self.emit_call(state, pc, (site, record), (&callees, arms), blocks);
        self.effects.reentries.push(blocks.0);
        // A returning call's completion is its activation's: the lane completes it with the
        // result, which the call left in its register (`LaneExit::Returned`).
        if site.returns {
            self.reload_result(state, site.result);
            return self.return_register(state, record, site.result);
        }
        self.complete_call(state, pc, site, returns, typed);
        true
    }

    /// Traces (`aot-lanes`) a call that leaves at `pc`: its origin, whether it raises from there, and its decoding.
    fn trace_leaving_call(
        &self,
        pc: usize,
        decoded: &Option<quench_runtime::staged::Operation<ir::Value, EmitProof>>,
    ) {
        if quench_runtime::trace::Channel::AotLanes.on() {
            eprintln!(
                "aot-lanes: function {} call at unit pc {pc} leaves: origin {:?}, raises from {}, decoded as a call site {}",
                self.inputs.function_id,
                self.inputs.unit.origins.get(pc),
                self.raises_from(pc),
                matches!(
                    decoded,
                    Some(quench_runtime::staged::Operation::Call(
                        quench_runtime::staged::CallOperation::Site(_)
                    ))
                )
            );
        }
    }

    /// The call site of the instruction at `pc` and the caller record it runs at, where native code can take its
    /// callee's exception (`Lowering::raises_from`): a call it cannot unwind from is made by the lane, and leaves here.
    pub(super) fn call_site(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<(u32, quench_runtime::staged::Invocation)> {
        use quench_runtime::staged::{CallOperation, Operation};
        let decoded = Operation::<ir::Value, EmitProof>::decode(
            instruction,
            quench_runtime::staged::DecodeContext::of(self.inputs.program),
        );
        // A callee's exception must go where native code takes it (`Lowering::raises_from`): a call
        // it cannot unwind from is made by the lane.
        let origin = self
            .inputs
            .unit
            .origins
            .get(pc)
            .copied()
            .filter(|_| self.raises_from(pc));
        let (
            Some(super::super::lane_unit::Origin::Caller(record)),
            Some(Operation::Call(CallOperation::Site(site))),
        ) = (origin, decoded)
        else {
            self.trace_leaving_call(pc, &decoded);
            self.exit(state, pc as u32);
            return None;
        };
        Some((record, site))
    }

    /// The blocks of the call at `pc`: its completion, its miss and its exception, the last filled from the state the call is made in.
    /// Returns them as (completed, missed, raised).
    pub(super) fn open_call(
        &mut self,
        state: &mut State,
        pc: usize,
        record: u32,
    ) -> (ir::Block, ir::Block, ir::Block) {
        let missed = self.guard_exit(state, pc as u32);
        self.home_written(state, pc);
        let completed = self.builder.create_block();
        let raised = cold_block(&mut self.builder);
        let entered = self.builder.create_block();
        // The callee's exception block is filled before the call's blocks, from the state the call is made in.
        self.goto(entered, &[]);
        self.raised_call(state, pc, record, raised);
        self.builder.switch_to_block(entered);
        (completed, missed, raised)
    }

    /// The declared result the call's completion conforms to: the callee's, where every candidate declares the same one.
    pub(super) fn declared_call_result(
        &self,
        callees: &[&DirectCallee],
        site: quench_runtime::staged::Invocation,
    ) -> Option<Type> {
        callees
            .iter()
            .filter(|_| !site.constructs())
            .map(|callee| declared::declared_return(self.inputs.program, callee.target.function))
            .reduce(|first, next| if first == next { first } else { None })
            .flatten()
    }

    /// The call's native part: a polymorphic or closed-set switch, or the staged call of its one callee. The result a
    /// bound callee's summary types (`call_results`), with the block its native return continues at, where the call has one.
    pub(super) fn emit_call(
        &mut self,
        state: &mut State,
        pc: usize,
        (site, record): (quench_runtime::staged::Invocation, u32),
        (callees, arms): (&[&DirectCallee], &[ProvenCall]),
        blocks: (ir::Block, ir::Block, ir::Block),
    ) -> Option<(Type, ir::Block)> {
        match site.callee {
            quench_runtime::staged::forms::Callee::Register(register)
                if callees.len() >= MIN_POLYMORPHIC_CALLEES && !site.constructs() =>
            {
                self.polymorphic_call(state, site, record, register, callees, blocks)
            }
            quench_runtime::staged::forms::Callee::Register(register)
                if callees.is_empty() && arms.len() >= MIN_CLOSED_SET_ARMS =>
            {
                self.closed_set_call(state, site, record, register, arms, blocks)
            }
            _ => {
                return self.direct_call(
                    state,
                    pc,
                    (site, record),
                    (callees.first().copied(), arms),
                    blocks,
                );
            }
        }
        None
    }

    /// The staged call of the body's one callee, which the call owns or the closed world proves, or the VM's call where it
    /// has none. Its typed result and the block its native return continues at (`emit_call`).
    pub(super) fn direct_call(
        &mut self,
        state: &mut State,
        pc: usize,
        (site, record): (quench_runtime::staged::Invocation, u32),
        (owned, arms): (Option<&DirectCallee>, &[ProvenCall]),
        (completed, missed, raised): (ir::Block, ir::Block, ir::Block),
    ) -> Option<(Type, ir::Block)> {
        use quench_runtime::staged::{CallOperation, Operation};
        let proven = arms.first().copied().filter(|_| arms.len() == 1);
        let callee = owned
            .map(DirectSite::Owned)
            .or(proven.map(DirectSite::Proven));
        let mut typed = None;
        if callee.is_some()
            && !site.returns
            && !site.constructs()
            && let Some(ty) = self
                .inputs
                .observed
                .at(pc)
                .filter(|ty| self.typed_native_result(pc, *ty))
        {
            let returned = self.builder.create_block();
            self.builder.append_block_param(returned, types::I64);
            typed = Some((ty, returned));
        }
        let generic = self.builder.create_block();
        let initializing = self.initializing_window(site, owned);
        let returned = typed.map(|(_, returned)| returned);
        let call = CallSite {
            callee,
            record,
            context: self.values.context,
            registers: self.values.registers_base,
            completed,
            returned,
            missed,
            raised,
            stop: self.call_out_stop(),
            leave: self.leave_site(),
            initializing,
        };
        self.step_with(
            state,
            frame::Edges::ValueGuarded { miss: generic },
            Operation::Call(CallOperation::Site(site)),
            StepWith {
                site: Some(Site::Call(call)),
                ..StepWith::default()
            },
        );
        typed
    }

    /// The register window of a construction of a stores-only constructor (`CallSite::initializing`), whose arguments are a
    /// window of the caller's registers: its receiver is allocated finished and its body not entered.
    pub(super) fn initializing_window(
        &self,
        site: quench_runtime::staged::Invocation,
        owned: Option<&DirectCallee>,
    ) -> Option<(Register, u16)> {
        match (site.arguments, owned) {
            // A forwarding site's target is the forwarded initializer, whose receiver its forwarder's plan
            // allocates (`DirectCallee::forwarder`): that path keeps its body.
            (quench_runtime::staged::Arguments::Window { first, count }, Some(callee))
                if site.constructs()
                    && callee.forwarder.is_none()
                    && self.initializes_on_construction(callee.target.function) =>
            {
                Some((first, count))
            }
            _ => None,
        }
    }
}
