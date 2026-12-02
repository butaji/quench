use super::*;

#[path = "instruction_steps/helpers.rs"]
mod helpers;

#[path = "instruction_steps/instructions.rs"]
mod instructions;

impl Lowering<'_, '_> {
    /// Lower the instruction at `pc`; whether control falls through to the next.
    /// The instruction at unit `pc`, which this body hands back to the lane, as an expensive fallback
    /// (`quench_runtime::fallback`), at its own function's instruction.
    #[cold]
    pub(super) fn unlowered_fallback(&self, pc: usize) {
        let (function, at) = match self.inputs.unit.origins.get(pc) {
            Some(super::super::lane_unit::Origin::Inlined { frame, pc }) => (
                self.inputs
                    .unit
                    .frames
                    .get(*frame)
                    .map_or(self.inputs.function_id, |call| call.target.function),
                *pc,
            ),
            Some(super::super::lane_unit::Origin::Caller(pc)) => (self.inputs.function_id, *pc),
            None => (self.inputs.function_id, pc as u32),
        };
        let what = if self.inputs.helpers == LaneHelpers::Ahead {
            "unlowered in an ahead image"
        } else {
            "unlowered"
        };
        quench_runtime::fallback::note(
            quench_runtime::fallback::Fallback::HelperCall,
            format_args!("{what}"),
            quench_runtime::fallback::Site::new(self.inputs.program, function, at),
        );
    }

    /// Prepares the proofs `state` holds for the instruction at `pc`.
    pub(super) fn prepare_instruction(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) {
        // A construction readiness a loop's entry tested holds only across quiet instructions
        // (`virtual_objects::hoist_constructions`): any other forgets it here, before its code.
        if !self.hoists.construct_ready.is_empty()
            && !self.keeps_constructions_ready(state, pc, instruction)
        {
            self.unready_constructions();
        }
        self.flow.left_here = self.inputs.generic.contains(&pc);
        self.advance_inductions(pc);
        if let Some(frame) = self
            .inputs
            .unit
            .markers
            .iter()
            .position(|marker| *marker == pc)
        {
            state.proofs.arrays.clear();
            // A call marker runs the call's guards and binds its frame's registers (from `base` up), and no guest
            // code: the views of the registers below stay proved.
            let base = self.inputs.unit.frames[frame].base;
            state.proofs.typed.retain(|view| view.register < base);
        } else if !retains_array_views(&self.inputs.program.constants, instruction) {
            state.proofs.arrays.clear();
            state.proofs.keep_typed_views();
        }
    }

    /// The kept receivers' step (`virtual_objects`): a dead one is dropped, a read of a field it keeps
    /// is its value, and an instruction that needs it as an object allocates it first. Whether the walk
    /// continues after the read, where the instruction was one.
    pub(super) fn virtual_step(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        if state.virtuals.is_empty() {
            return None;
        }
        state
            .virtuals
            .retain(|kept| self.is_live(pc, kept.register));
        if crate::compiled::meaning_compiled::is_get_field(instruction)
            && let Some(falls) = self.virtual_field(state, pc, instruction)
        {
            self.effects.native += 1;
            return Some(falls);
        }
        if !state.virtuals.is_empty() {
            if self.keeps_virtuals(state, pc, instruction) {
                self.drop_overwritten_virtuals(state, instruction);
            } else {
                self.materialize_virtuals(state, pc);
            }
        }
        None
    }

    /// The first staged row that lowers the instruction at `pc`, in the order the rows are tried; `Ran(None)` where none does.
    pub(super) fn dispatch_instruction(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        plain: bool,
    ) -> Step {
        self.dispatch_calls(state, pc, instruction, plain)
            .or_else(|| self.dispatch_rows(state, pc, instruction, plain))
            .or_else(|| self.dispatch_constants(state, pc, instruction, plain))
            .or_else(|| self.dispatch_fields(state, pc, instruction, plain))
            .or_else(|| self.dispatch_operators(state, pc, instruction, plain))
            .or_else(|| self.dispatch_allocations(state, pc, instruction, plain))
            .or_else(|| self.dispatch_jumps(state, pc, instruction, plain))
            .unwrap_or(Step::Ran(None))
    }

    /// The throws and the calls of the staged operations the tier's facts admit (`call_rows`).
    // HAND-WRITTEN [Meaning Throw]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn dispatch_calls(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        plain: bool,
    ) -> Option<Step> {
        Some(Step::Ran(match () {
            _ if quench_runtime::staged::meaning::means(
                instruction,
                quench_runtime::staged::meaning::Meaning::Throw,
            ) =>
            {
                self.throw(state, pc, instruction)
            }
            // A call, a construction in the caller's window and a return: the staged operations
            // the tier's facts admit (`call_rows`).
            _ if self.scalar_call_admitted(state, pc, instruction) => {
                Some(self.scalar_call(state, pc, instruction))
            }
            _ if plain && self.is_scalar_callee_load(pc, instruction) => {
                Some(self.scalar_callee_load(state, pc, instruction))
            }
            _ if self.is_call_row(instruction) => self.call_row_step(state, pc, instruction),
            _ if self.is_call_out(instruction) => Some(self.call_out_step(state, pc, instruction)),
            _ => return None,
        }))
    }

    /// The row of the instruction at `pc` where it is a call marker: its frame's inline call, else true.
    fn marker_row(&mut self, state: &mut State, pc: usize) -> bool {
        match self
            .inputs
            .unit
            .markers
            .iter()
            .position(|marker| *marker == pc)
        {
            Some(frame) => self.inline_call(state, pc, frame),
            None => true,
        }
    }

    /// The register and window rows, a global read, and the call marker's `Nop`.
    // HAND-WRITTEN [Operation LoadName; Operation Nop; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn dispatch_rows(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        plain: bool,
    ) -> Option<Step> {
        Some(Step::Ran(match () {
            _ if self.is_register_row(instruction) => {
                Some(self.register_step(state, pc, instruction))
            }
            _ if self.is_window_row(pc, instruction) => {
                Some(self.window_step(state, pc, instruction))
            }
            _ if matches!(
                quench_runtime::staged::Operation::<(), ()>::decode_load_name(instruction, ()),
                Some(quench_runtime::staged::Operation::LoadName { .. })
            ) && plain
                && self.inputs.global_reads.contains_key(&pc) =>
            {
                Some(self.global_read(state, pc, instruction))
            }
            _ if matches!(
                super::super::decoded(instruction),
                Some(quench_runtime::staged::Operation::Nop)
            ) && plain =>
            {
                Some(self.marker_row(state, pc))
            }
            _ => return None,
        }))
    }

    /// The constant loads, the numeric return, and the root constant and capture reads.
    // HAND-WRITTEN [Meaning LoadConst; Operation Return; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn dispatch_constants(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        plain: bool,
    ) -> Option<Step> {
        Some(match () {
            _ if plain
                && quench_runtime::staged::meaning::means(
                    instruction,
                    quench_runtime::staged::meaning::Meaning::LoadConst,
                ) =>
            {
                self.load_constant_step(state, pc, instruction)
            }
            _ if matches!(
                crate::compiled::decoded(instruction),
                Some(quench_runtime::staged::Operation::Return { .. })
            ) && plain
                && self.analysis.completion.numeric() =>
            {
                self.return_number(state, instruction.register_a(), pc as u32);
                Step::Ran(Some(false))
            }
            // A capture's read or store, by its staged row.
            // A read of a written-once root binding whose function is held (`root_constant_read`).
            _ if plain && self.root_constant_at(pc).is_some() => {
                Step::Ran(self.root_constant_read(state, pc, instruction))
            }
            _ if self.is_capture_row(pc, instruction) => {
                Step::Ran(Some(self.capture_step(state, pc, instruction)))
            }
            _ => return None,
        })
    }

    /// The field reads and stores, the element rows, and the function names.
    // HAND-WRITTEN [Meaning SetFunctionName]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn dispatch_fields(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        plain: bool,
    ) -> Option<Step> {
        Some(Step::Ran(match () {
            _ if crate::compiled::meaning_compiled::is_get_field(instruction)
                && instruction.result_flags()
                    & !(quench_runtime::bytecode::SET_THIS_REGISTER
                        | quench_runtime::bytecode::RETURN_REGISTER)
                    == 0 =>
            {
                self.get_field_row(state, pc, instruction)
            }
            _ if self.is_element_row(instruction) => {
                Some(self.element_step(state, pc, instruction))
            }
            _ if quench_runtime::staged::meaning::means(
                instruction,
                quench_runtime::staged::meaning::Meaning::SetFunctionName,
            ) && plain
                && self.analysis.completion.status_and_pc() =>
            {
                self.function_name(state, pc, instruction)
            }
            _ if matches!((plain, instruction.op().field_store()), (true, Some(_))) => {
                self.set_field(state, pc, instruction)
            }
            _ => return None,
        }))
    }

    /// A named read's row: the native member, own constant or field read, and the declared member type it enters its
    /// destination with.
    pub(super) fn get_field_row(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        let ran = self
            .fold_native_member(state, pc, instruction)
            .or_else(|| self.fold_own_constant(state, pc, instruction))
            .or_else(|| self.get_field(state, pc, instruction));
        // A named read of a declared parameter's member enters its destination with the member's type.
        if ran == Some(true)
            && !instruction.writes_current_this()
            && !instruction.returns_from_frame()
        {
            if let (Some(base), Some((parts, None))) = (
                self.field_base(pc, instruction)
                    .and_then(|base| base.register_index()),
                self.field_chain(instruction),
            ) {
                if let [(atom, _)] = parts.as_slice() {
                    self.conform_declared_member_read(
                        state,
                        pc,
                        base,
                        *atom,
                        instruction.result_register(),
                    );
                }
            }
        }
        ran
    }

    /// The numeric operators, `typeof`, and the unary operators.
    // HAND-WRITTEN [Meaning NumericBinary; Meaning NumericUnary]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn dispatch_operators(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        plain: bool,
    ) -> Option<Step> {
        Some(Step::Ran(match () {
            _ if quench_runtime::staged::meaning::means(
                instruction,
                quench_runtime::staged::meaning::Meaning::NumericBinary,
            ) && instruction.numeric_local_target().is_none() =>
            {
                self.operator(state, pc, instruction)
                    .or_else(|| self.binary_call_out(state, pc, instruction))
            }
            _ if self.is_typeof_index_unary(instruction, plain) => {
                self.typeof_index(state, pc, instruction)
            }
            _ if self.is_typeof_test_unary(instruction) => self.typeof_test(state, pc, instruction),
            _ if quench_runtime::staged::meaning::means(
                instruction,
                quench_runtime::staged::meaning::Meaning::NumericUnary,
            ) && instruction.register_b() < self.inputs.unit.registers =>
            {
                self.unary(state, pc, instruction)
            }
            _ => return None,
        }))
    }

    /// Whether `instruction` is the `typeof` index of a register of the unit.
    // HAND-WRITTEN [Meaning Unary]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn is_typeof_index_unary(&self, instruction: WideInstruction, plain: bool) -> bool {
        quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::Unary,
        ) && plain
            && instruction.unary_operator() == quench_runtime::bytecode::UNARY_TYPEOF_INDEX
            && instruction.register_b() < self.inputs.unit.registers
    }

    /// Whether `instruction` is a fused `typeof` test, which a lane with helpers lowers.
    // HAND-WRITTEN [Meaning Unary]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn is_typeof_test_unary(&self, instruction: WideInstruction) -> bool {
        quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::Unary,
        ) && quench_runtime::bytecode::typeof_test(instruction.unary_operator()).is_some()
            && !self.inputs.helpers.is_numeric()
    }

    /// The allocations, constructions, and the entry function's `arguments` reads.
    // HAND-WRITTEN [Meaning ArgumentGet; Operation ArgumentsLength]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn dispatch_allocations(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        plain: bool,
    ) -> Option<Step> {
        let pc32 = pc as u32;
        Some(Step::Ran(match () {
            _ if self.allocation_row(pc, instruction) => {
                Some(self.allocation(state, pc, instruction))
            }
            _ if self.is_construction(instruction) => self.construct(state, pc, instruction),
            // The entry function's own `arguments` binding, whose values the activation kept
            // or an unmaterialized binding holds; an inlined callee's reads its own, which no
            // window of this activation holds.
            _ if plain
                && matches!(
                    crate::compiled::decoded(instruction),
                    Some(quench_runtime::staged::Operation::ArgumentsLength { .. })
                )
                && self.own_arguments_read(pc, instruction) =>
            {
                self.arguments_length(state, pc32, instruction)
            }
            _ if plain
                && quench_runtime::staged::meaning::means(
                    instruction,
                    quench_runtime::staged::meaning::Meaning::ArgumentGet,
                )
                && self.own_arguments_read(pc, instruction) =>
            {
                self.arguments_get(state, pc32, instruction)
            }
            _ => return None,
        }))
    }

    /// The jumps, branch tables and compare jumps, which end the walk's path or continue it by their edges.
    // HAND-WRITTEN [Meaning Jump; Operation JumpIf; Operation Number; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn dispatch_jumps(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        plain: bool,
    ) -> Option<Step> {
        if !plain {
            return None;
        }
        Some(match () {
            _ if quench_runtime::staged::meaning::means(
                instruction,
                quench_runtime::staged::meaning::Meaning::Jump,
            ) =>
            {
                return Some(Step::Leave(self.jump(state, pc, instruction)));
            }
            _ if instruction.op().control_flow_layout() == ControlFlowLayout::BranchTable => {
                return Some(Step::Leave(self.branch_table(state, pc, instruction)));
            }
            _ if matches!(
                crate::compiled::decoded(instruction),
                Some(quench_runtime::staged::Operation::Number(
                    quench_runtime::staged::NumberOperation::IntCase { .. }
                ))
            ) =>
            {
                Step::Ran(self.int_case_index(state, pc, instruction))
            }
            _ if matches!(
                super::super::decoded(instruction),
                Some(quench_runtime::staged::Operation::JumpIf { .. })
            ) =>
            {
                self.jump_if_step(state, pc, instruction);
                Step::Leave(false)
            }
            _ if self.is_compare_jump(instruction) => {
                if self.compare_jump(state, pc, instruction) {
                    return Some(Step::Leave(false));
                }
                Step::Ran(None)
            }
            _ => return None,
        })
    }

    /// A `JumpIf`: its branch's guard, the staged branch and the two blocks it continues in.
    // HAND-WRITTEN [Operation JumpIf]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn jump_if_step(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) {
        let target = instruction.jump_target() as usize;
        let exit = self.guard_exit(state, pc as u32);
        let taken_block = self.builder.create_block();
        let fall_block = self.builder.create_block();
        self.step(
            state,
            frame::Edges::Branch {
                target: taken_block,
                following: fall_block,
                miss: exit,
            },
            quench_runtime::staged::Operation::JumpIf {
                register: instruction.register_a(),
                taken: matches!(
                    crate::compiled::decoded(instruction),
                    Some(quench_runtime::staged::Operation::JumpIf { taken: true, .. })
                ),
            },
        );
        self.continue_branch(state, pc, target, taken_block, fall_block);
    }

    /// The end of a body whose helper neither completed nor missed: a termination stops with its
    /// status, and any other `status` is a leave in a callee.
    pub(super) fn stop_by_status(&mut self, status: ir::Value) {
        let terminated = self.raw_compare_imm(Relation::Equal, status, LANE_CALL_TERMINATED as i64);
        let stopped = self.builder.create_block();
        let callee = self.builder.create_block();
        self.branch_if(terminated, (stopped, &[]), (callee, &[]));
        self.builder.switch_to_block(stopped);
        let terminate = self.raw_const(Lane::I32, TERMINATED_STATUS);
        self.leave_with(terminate, None);
        self.builder.switch_to_block(callee);
        let word = self.raw_const(Lane::I64, LaneExit::Callee.word() as i64);
        let stop = self.analysis.stop;
        self.goto(stop, &[word]);
    }

    /// A helper's result, read from the lane's register `destination` as the register's value.
    pub(super) fn reload_result(&mut self, state: &mut State, destination: Register) {
        let base = self.values.registers_base;
        let bits = self.raw_load(
            Lane::I64,
            regions::frame(),
            base,
            register_offset(destination),
        );
        self.set_tagged(state, destination, bits);
        state.proofs.homed.insert(usize::from(destination));
    }

    /// The registers the body wrote that are live at `pc`: what a helper reads from the lane's file.
    pub(super) fn spilled(&self, pc: usize) -> Vec<Register> {
        self.flow
            .written
            .iter()
            .map(|register| register as Register)
            .take_while(|register| *register < self.inputs.unit.caller_registers)
            .filter(|register| self.is_live(pc, *register))
            .collect()
    }

    /// The live registers the body wrote since their last write-back, stored to the lane's registers for a
    /// helper to read. A register whose slot is current (`LocalProofs::homed`) is neither boxed nor stored.
    pub(super) fn home_written(&mut self, state: &mut State, pc: usize) {
        for register in self.spilled(pc) {
            let index = usize::from(register);
            if state.proofs.homed.contains(index) {
                continue;
            }
            let bits = self.tagged(state, register);
            let base = self.values.registers_base;
            self.store_word(regions::frame(), bits, base, register_offset(register));
            state.proofs.homed.insert(index);
        }
    }

    /// A relation's predicate: `instanceof` by the prototype chain (`instance_of`),
    /// (in)equality of operands not both Numbers (`equality`), every other relation of Numbers.
    pub(super) fn relation(
        &mut self,
        state: &mut State,
        pc: u32,
        operator: u32,
        left: Operand,
        right: Operand,
    ) -> Option<ir::Value> {
        let numbers = self.is_number_operand(state, left) && self.is_number_operand(state, right);
        // A frameless Number region has no VM helper capability (`LaneHelpers::Numeric`).
        let helpers = !self.inputs.helpers.is_numeric();
        if operator == oxc_ast::ast::BinaryOperator::Instanceof as u32 {
            return helpers
                .then(|| self.instance_of(state, pc, left, right))
                .flatten();
        }
        if !numbers
            && self.operands_supported(left, right)
            && let Some(relation) = self.mixed_relation(state, pc, operator, (left, right), helpers)
        {
            return relation;
        }
        self.number_relation(state, pc, operator, left, right)
    }

    /// Whether `operand` is a Number in the facts `state` holds.
    pub(super) fn is_number_operand(&self, state: &State, operand: Operand) -> bool {
        super::super::facts::operand_type(&self.inputs.program.constants, operand, |register| {
            state.values[usize::from(register)].value.ty
        })
        .is_subtype(Type::NUMBER)
    }

    /// The predicate of a relation of operands not both Numbers, both supported: a strict equality with a Number, another
    /// (in)equality, or the interpreter's own rule for strings and `in`. `None` where none of these is the relation.
    pub(super) fn mixed_relation(
        &mut self,
        state: &mut State,
        pc: u32,
        operator: u32,
        (left, right): (Operand, Operand),
        helpers: bool,
    ) -> Option<Option<ir::Value>> {
        match super::super::operations::equality_operator(operator) {
            Some((true, negated))
                if self.is_number_operand(state, left) || self.is_number_operand(state, right) =>
            {
                let (number, other) = if self.is_number_operand(state, left) {
                    (left, right)
                } else {
                    (right, left)
                };
                let equal = self.number_strict_equality(state, pc, number, other);
                Some(equal.map(|equal| self.negated_if(equal, negated)))
            }
            Some((strict, negated)) if helpers => {
                let equal = self.equality(state, pc, left, right, strict);
                Some(equal.map(|equal| self.negated_if(equal, negated)))
            }
            // A relation of operands not both Numbers (strings, `in`): the interpreter's own
            // rule (`lane_decision`) through the pure `Decide` helper; where only the full step
            // decides (a coercion that may run guest code), the region leaves at the test.
            None if helpers => Some(self.decided_relation(state, pc, operator, left, right)),
            _ => None,
        }
    }

    /// `equal` negated where `negated`.
    pub(super) fn negated_if(&mut self, equal: ir::Value, negated: bool) -> ir::Value {
        if negated {
            self.raw_binary_imm(Binary::Xor, equal, 1)
        } else {
            equal
        }
    }

    /// A helper's call, by its address in the running image's table (`LaneHelpers::address`).
    pub(super) fn helper_call(&mut self, helper: LaneHelper, arguments: &[ir::Value]) -> ir::Value {
        let address = self.inputs.helpers.target(&mut self.builder, helper);
        emit_lane_helper_call(&mut self.builder, self.values.payload, address, arguments)
    }

    /// The property arena's base again, which an allocation may have moved.
    pub(super) fn reload_property_arena(&mut self) {
        let properties = self
            .flow
            .entry
            .as_ref()
            .expect("entry facts")
            .receiver
            .properties;
        let (values, _) = emit_js_property_values(&mut self.builder, self.values.payload);
        self.builder.def_var(properties, values);
    }

    /// After a helper that allocated, which may move the property arena: the projections
    /// into it retire and its base reloads.
    pub(super) fn allocated(&mut self, state: &mut State) {
        state.proofs.layouts.clear();
        state.proofs.global = None;
        self.reload_property_arena();
    }

    /// After a helper that may also have changed any object's shape or storage (a
    /// construction, an adding store): every proof of an object retires, as another register
    /// may name it.
    pub(super) fn reshaped(&mut self, state: &mut State) {
        state.call_effect();
        self.reload_property_arena();
    }

    /// A fused `typeof value === name` (`bytecode::typeof_test`): an immediate value's tag
    /// decides it, as `Vm::typeof_test_value` would, and a heap value's cell the VM reads
    /// (`typeof_is_in_lane`). A returning test completes the activation with its Boolean.
    pub(super) fn typeof_test(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        let (index, negated) = quench_runtime::bytecode::typeof_test(instruction.unary_operator())?;
        let completes = self.test_completion(pc, instruction)?;
        let value = self.tagged(state, instruction.register_b());
        let immediate = self.immediate_typeof(value, index);
        let heap = quench_runtime::staged::value::is_heap(&mut emit(&mut self.builder), value);
        let (cell, join) = (self.builder.create_block(), self.builder.create_block());
        let holds = self.builder.append_block_param(join, types::I8);
        self.branch_if(heap, (cell, &[]), (join, &[immediate]));
        self.builder.switch_to_block(cell);
        let tested = self.raw_const(Lane::I64, index as i64);
        let is = self.helper_call(LaneHelper::TypeofIs, &[value, tested]);
        let is = self.raw_unary(Unary::Narrow(Lane::I8), is);
        self.goto(join, &[is]);
        self.builder.switch_to_block(join);
        let holds = self.negated_if(holds, negated);
        let boolean = self.boolean(holds);
        if let Some(record) = completes {
            self.return_value(record, boolean);
            return Some(false);
        }
        self.set_boolean(state, instruction.result_register(), boolean);
        Some(true)
    }

    /// The record a returning test completes the activation at (`Some(None)` for a test that does not return), where it lowers.
    pub(super) fn test_completion(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<Option<u32>> {
        match (
            instruction.returns_from_frame(),
            self.inputs.unit.origins.get(pc).copied(),
        ) {
            (false, _) if instruction.result_flags() == 0 => Some(None),
            (true, Some(super::super::lane_unit::Origin::Caller(record)))
                if self.analysis.completion.status_and_pc() =>
            {
                Some(Some(record))
            }
            _ => None,
        }
    }

    /// Whether `value` is an immediate the `typeof` name `index` names, by the VM's own rule.
    pub(super) fn immediate_typeof(&mut self, value: ir::Value, index: usize) -> ir::Value {
        let named = |sample: Value| {
            quench_runtime::vm::coercion::immediate_typeof_index(sample) == Some(index)
        };
        let mut immediate = self.raw_const(Lane::I8, 0);
        if named(Value::number(0.0)) {
            let double =
                quench_runtime::staged::value::is_double(&mut emit(&mut self.builder), value);
            let int = is_int_tagged(&mut self.builder, value);
            let number = self.raw_binary(Binary::Or, double, int);
            immediate = self.raw_binary(Binary::Or, immediate, number);
        }
        for sample in [Value::UNDEFINED, Value::DELETED, Value::NULL] {
            if named(sample) {
                let same = self.raw_compare_imm(Relation::Equal, value, sample.to_bits() as i64);
                immediate = self.raw_binary(Binary::Or, immediate, same);
            }
        }
        if named(Value::TRUE) {
            let boolean =
                quench_runtime::staged::value::is_boolean(&mut emit(&mut self.builder), value);
            immediate = self.raw_binary(Binary::Or, immediate, boolean);
        }
        immediate
    }

    /// `operation` by the interpreter's semantics (`staged::step`) on the emit stage, with
    /// `edges` as its control edges. The lane specializer decides every truthiness itself, so
    /// no step is left unresolved.
    pub(super) fn step(
        &mut self,
        state: &mut State,
        edges: frame::Edges,
        operation: quench_runtime::staged::Operation<ir::Value, EmitProof>,
    ) -> quench_runtime::staged::Step<ir::Value, ()> {
        self.step_with(state, edges, operation, StepWith::default())
    }

    /// `step` of a named field access: the frame holds the `plans` the sites proved and what
    /// the access already has (`HeldRead`), and the stage addresses the property arena.
    pub(super) fn field_step(
        &mut self,
        state: &mut State,
        edges: frame::Edges,
        operation: quench_runtime::staged::Operation<ir::Value, EmitProof>,
        access: (&LanePlans<'_>, HeldRead),
    ) -> quench_runtime::staged::Step<ir::Value, ()> {
        self.step_with(
            state,
            edges,
            operation,
            StepWith {
                access: Some(access),
                ..StepWith::default()
            },
        )
    }
}
