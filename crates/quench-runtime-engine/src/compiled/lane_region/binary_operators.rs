use super::*;

#[path = "binary_operators/seeds.rs"]
mod seeds;
#[path = "binary_operators/unary_refusal.rs"]
mod unary_refusal;
use seeds::*;

impl Lowering<'_, '_> {
    /// Whether a store of a loop region that its in-place arms miss leaves at its PC rather than
    /// calling the VM's store: the call would spill every value live across the loop and keep the
    /// loop's poll (a reentry). A store left at often enough is widened (`LoopTier::left_at`), and
    /// the recompile takes the VM's store there.
    pub(super) fn store_leaves(&self) -> bool {
        matches!(self.analysis.coverage, Coverage::Loop { .. })
            && !self.inputs.generic.contains(&self.flow.at)
    }

    /// What a store the VM may have completed changes: an adding entry reshapes any object, so
    /// every proof of one retires and the receiver's facts load again; the VM's own-field hit
    /// writes a field, which a prototype's Stable facts may have named.
    pub(super) fn after_store(&mut self, state: &mut State, join: StoreJoin) {
        self.forget_append_rooms(self.flow.at);
        match join {
            StoreJoin::Add => {
                self.reshaped(state);
                self.reload_receiver();
            }
            StoreJoin::Host | StoreJoin::Bound => state.proofs.stable = false,
        }
    }

    /// The store `operation` as one row step under `plan` and the `held` facts of its access.
    pub(super) fn store_step(
        &mut self,
        state: &mut State,
        operation: quench_runtime::staged::Operation<ir::Value, EmitProof>,
        (plan, held): (StorePlan, HeldRead),
        exit: ir::Block,
    ) -> Option<()> {
        let plans = LanePlans {
            store: Some(plan),
            ..LanePlans::NONE
        };
        match self.field_step(
            state,
            frame::Edges::ValueGuarded { miss: exit },
            operation,
            (&plans, held),
        ) {
            quench_runtime::staged::Step::Value(_) => Some(()),
            _ => None,
        }
    }

    /// The receiver's shape and storage kind again, and the entry's tests of its shape, after
    /// a store that may have changed them (`emit_lane_receiver`, `Lowering::entry_facts`).
    pub(super) fn reload_receiver(&mut self) {
        let entry = self.flow.entry.as_ref().expect("entry facts");
        let (object_var, shape_var, inline_var) = (
            entry.receiver.object,
            entry.receiver.shape,
            entry.receiver.inline,
        );
        let tests: Vec<(u32, Variable)> = entry
            .receiver_shapes
            .iter()
            .map(|(shape, variable)| (*shape, *variable))
            .collect();
        let object = self.builder.use_var(object_var);
        let (found, done) = (self.builder.create_block(), self.builder.create_block());
        let present = self.raw_compare_imm(Relation::NotEqual, object, 0);
        self.branch_if(present, (found, &[]), (done, &[]));
        self.builder.switch_to_block(found);
        let (shape, _, inline, _) =
            super::super::object_slots::shape_and_inline(&mut self.builder, object);
        self.builder.def_var(shape_var, shape);
        self.builder.def_var(inline_var, inline);
        self.goto(done, &[]);
        self.builder.switch_to_block(done);
        let shape = self.builder.use_var(shape_var);
        for (expected, variable) in tests {
            let same = self.raw_compare_imm(Relation::Equal, shape, i64::from(expected));
            self.builder.def_var(variable, same);
        }
    }

    /// Whether the run admits a direct store of `atom`. A run that calls may meet a method
    /// cache that names the atom only after a call; one that does not tests it once, at
    /// entry (`Lowering::entry_facts`).
    pub(super) fn store_atom_admitted(
        &mut self,
        state: &mut State,
        atom: Atom,
        exit: ir::Block,
    ) -> ir::Value {
        self.store_atom_admission(state, atom, exit).0
    }

    /// `store_atom_admitted`, and where the run tests both at the store, its two parts: that its
    /// stores specialize, and that no method cache names the atom (`HeldRead::split`), which an
    /// in-place arm may do without for a quiet store (`store::admit_named`).
    pub(super) fn store_atom_admission(
        &mut self,
        state: &mut State,
        atom: Atom,
        exit: ir::Block,
    ) -> (ir::Value, Option<(ir::Value, ir::Value)>) {
        if !self.analysis.native_calls {
            return (
                self.builder
                    .use_var(self.flow.entry.as_ref().expect("entry facts").store_atoms[&atom]),
                None,
            );
        }
        if let Some(held) = self.called_held_atom(state, atom, exit) {
            return (held, None);
        }
        if let Some(held) = self.online_store_held(state, atom, exit) {
            return (held, None);
        }
        self.emit_store_atom_admission(atom)
    }

    /// The arithmetic domain of a unary operation over `source`: int32 where the source is an int32, else a double.
    fn source_domain(state: &State, source: u16) -> quench_runtime::staged::Domain {
        if state.values[usize::from(source)]
            .value
            .ty
            .is_subtype(Type::INT32)
        {
            quench_runtime::staged::Domain::Int32
        } else {
            quench_runtime::staged::Domain::Float64
        }
    }

    /// `+source` or `-source` of a Number: the shared Number unary denotation, with the
    /// source's representation. A non-Number source leaves at its exact PC for the general
    /// coercion, and an int32 negation that overflows widens and leaves.
    // HAND-WRITTEN [Operation Number]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn unary(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        // A returning result completes the activation as a returning binary's does.
        let returns = instruction.returns_from_frame();
        if self.unary_refused(instruction, pc, returns) {
            return None;
        }
        let operation = crate::compiled::number_unary(instruction, instruction.unary_operator())?;
        let source = instruction.register_b();
        let domain = Self::source_domain(state, source);
        let exit = self.guard_exit(state, pc as u32);
        let operation = quench_runtime::staged::Operation::Number(
            quench_runtime::staged::NumberOperation::Unary {
                destination: instruction.result_register(),
                source: quench_runtime::bytecode::Operand::register(source),
                operation,
                domain,
            },
        );
        self.step(state, frame::Edges::ValueGuarded { miss: exit }, operation);
        if returns {
            self.complete_result(state, pc, instruction.result_register());
            return Some(false);
        }
        Some(true)
    }

    pub(super) fn binary(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        let returns = instruction.returns_from_frame();
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        if !self.binary_lowers_here(pc, instruction, returns)
            || !self.operands_supported(left, right)
        {
            return None;
        }
        let destination = instruction.result_register();
        let kinds = BinaryKinds::of(instruction);
        // Arithmetic takes Number constants; a relation decides its own (`relation`).
        if kinds.numeric() && self.has_non_number_constant((left, right)) {
            return None;
        }
        let exit = self.guard_exit(state, pc as u32);
        if let Some(arithmetic) = kinds.arithmetic
            && let Some(next) = self.wrapping_or_zero_next(pc, instruction, arithmetic, destination)
        {
            return self.wrapping_arithmetic_or_zero(
                state,
                pc,
                next,
                arithmetic,
                (left, right),
                exit,
            );
        }
        if !self.binary_operation(state, pc, instruction, kinds, exit)? {
            return Some(false);
        }
        self.finish_binary(state, pc, destination, returns)
    }

    /// Whether `left` and `right` are both operands the lowering supports.
    pub(super) fn operands_supported(&self, left: Operand, right: Operand) -> bool {
        self.operand_supported(left) && self.operand_supported(right)
    }

    /// The completion of a binary whose result is defined: a returning one completes the activation with it.
    pub(super) fn finish_binary(
        &mut self,
        state: &mut State,
        pc: usize,
        destination: Register,
        returns: bool,
    ) -> Option<bool> {
        if returns && self.analysis.completion.numeric() {
            self.return_number(state, destination, pc as u32);
            return Some(false);
        }
        if returns {
            self.complete_result(state, pc, destination);
            self.effects.native += 1;
            return Some(false);
        }
        Some(true)
    }

    /// Whether a binary at `pc` lowers where it is: it does not write `this`, and a returning result completes the
    /// activation from its own register, at its caller record (`Lowering::complete`); an inlined callee's is the
    /// unit's binary, move and jump (`lane_unit`). A jump to the function's dead terminal `Return` instead would
    /// leave there: no block starts at it.
    pub(super) fn binary_lowers_here(
        &self,
        pc: usize,
        instruction: WideInstruction,
        returns: bool,
    ) -> bool {
        if instruction.writes_current_this() || (instruction.result_flags() != 0 && !returns) {
            return false;
        }
        !returns
            || matches!(
                self.inputs.unit.origins.get(pc),
                Some(super::super::lane_unit::Origin::Caller(_))
            )
    }

    /// Whether either of `operands` is a constant that is no Number.
    pub(super) fn has_non_number_constant(&self, (left, right): (Operand, Operand)) -> bool {
        [left, right].iter().any(|operand| {
            operand.kind() == Some(OperandKind::Constant)
                && self
                    .inputs
                    .program
                    .constants
                    .get(usize::from(operand.payload()))
                    .and_then(super::super::facts::immediate)
                    .and_then(Value::as_number)
                    .is_none()
        })
    }

    /// The `| 0` that follows the wrapping arithmetic of `instruction` at `pc` and consumes its result alone, where it does.
    pub(super) fn wrapping_or_zero_next(
        &self,
        pc: usize,
        instruction: WideInstruction,
        arithmetic: super::super::operations::NumberArithmetic,
        destination: Register,
    ) -> Option<WideInstruction> {
        if !(arithmetic.int32_projection_is_wrapping()
            && !self.flow.left_here
            && instruction.result_flags() == 0)
        {
            return None;
        }
        let next = self.inputs.unit.instructions.get(pc + 1).copied()?;
        (self.is_or_zero_of(next, destination)
            && self.analysis.blocks[pc + 1].is_none()
            && (next.result_register() == destination
                || !self.is_live(pc + AFTER_NEXT_PC, destination)))
        .then_some(next)
    }

    /// Whether `next` is `destination | 0`, a binary that defines no flagged result.
    // HAND-WRITTEN [Meaning Binary]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn is_or_zero_of(&self, next: WideInstruction, destination: Register) -> bool {
        next.result_flags() == 0
            && quench_runtime::staged::meaning::means(
                next,
                quench_runtime::staged::meaning::Meaning::Binary,
            )
            && crate::compiled::number_bitwise(next, next.binary_operator())
                == Some(super::super::operations::NumberBitwise::Or)
            && next.operand_b().register_index() == Some(destination)
            && super::super::facts::constant_number(
                &self.inputs.program.constants,
                next.operand_c(),
            ) == Some(0.0)
    }

    /// The wrapping arithmetic of `left` and `right` fused with the `| 0` that `next` is.
    pub(super) fn wrapping_arithmetic_or_zero(
        &mut self,
        state: &mut State,
        pc: usize,
        next: WideInstruction,
        arithmetic: super::super::operations::NumberArithmetic,
        (left, right): (Operand, Operand),
        exit: ir::Block,
    ) -> Option<bool> {
        // No source edge or observer can see the intermediate Number.
        // A failed input proof resumes before the arithmetic, and the
        // consumer cannot fail once these signed-int32 inputs are proved.
        let left = self.operand_int(state, left, exit)?;
        let right = self.operand_int(state, right, exit)?;
        let bits = quench_runtime::staged::number_machine::wrapping_int32_arithmetic(
            &mut super::super::object_slots::emit(&mut self.builder),
            arithmetic,
            left,
            right,
        );
        self.set_int(state, next.result_register(), bits);
        self.flow.consumed.insert(pc + 1);
        Some(true)
    }

    /// The operation of a binary: the remainder, arithmetic, bitwise operation or relation it is, defining its destination.
    /// Whether the instruction goes on to its completion (`false` where the remainder left).
    pub(super) fn binary_operation(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        BinaryKinds {
            arithmetic,
            bitwise,
            remainder,
        }: BinaryKinds,
        exit: ir::Block,
    ) -> Option<bool> {
        let destination = instruction.result_register();
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        match (arithmetic, bitwise) {
            _ if remainder => {
                if !self.remainder(state, pc, destination, [left, right], exit) {
                    return Some(false);
                }
            }
            (Some(arithmetic), _) => {
                self.arithmetic(state, pc, instruction, arithmetic, exit)?;
            }
            (_, Some(bitwise)) => {
                self.bitwise_operation(state, destination, bitwise, (left, right), exit)?;
            }
            // A relation's Boolean, from the predicate a branch on it would test.
            _ => {
                let holds =
                    self.relation(state, pc as u32, instruction.binary_operator(), left, right)?;
                let boolean = self.boolean(holds);
                self.set_boolean(state, destination, boolean);
            }
        }
        Some(true)
    }

    /// A bitwise operation of `left` and `right`, whose int32 operands are proved or leave through `exit`.
    pub(super) fn bitwise_operation(
        &mut self,
        state: &mut State,
        destination: Register,
        bitwise: super::super::operations::NumberBitwise,
        (left, right): (Operand, Operand),
        exit: ir::Block,
    ) -> Option<()> {
        let left_int = self.operand_to_int32(state, left, exit)?;
        let right_int = self.operand_to_int32(state, right, exit)?;
        let right_constant =
            super::super::facts::constant_number(&self.inputs.program.constants, right);
        if !bitwise.result_is_int32(right_constant) {
            let number = quench_runtime::staged::number_machine::number_bitwise(
                &mut super::super::object_slots::emit(&mut self.builder),
                bitwise,
                left_int,
                right_int,
            );
            self.set_number(state, destination, number);
        } else {
            let result = quench_runtime::staged::number_machine::int32_bitwise(
                &mut super::super::object_slots::emit(&mut self.builder),
                bitwise,
                left_int,
                right_int,
            );
            self.set_int(state, destination, result);
        }
        Some(())
    }

    /// Completes the activation with `destination`, the result of the returning operator at the
    /// caller record `pc` (`RETURN_REGISTER`). The completion names the function's terminal
    /// `Return` where it has one, whose register the lane reads it from, else the operator's own
    /// record.
    // HAND-WRITTEN [Operation Return; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn complete_result(&mut self, state: &mut State, pc: usize, destination: Register) {
        let terminal = self
            .inputs
            .unit
            .instructions
            .len()
            .checked_sub(1)
            .filter(|terminal| {
                matches!(
                    crate::compiled::decoded(self.inputs.unit.instructions[*terminal]),
                    Some(quench_runtime::staged::Operation::Return { .. })
                )
            })
            .and_then(|terminal| match self.inputs.unit.origins.get(terminal) {
                Some(super::super::lane_unit::Origin::Caller(record)) => Some((
                    *record,
                    self.inputs.unit.instructions[terminal].register_a(),
                )),
                _ => None,
            });
        let Some(super::super::lane_unit::Origin::Caller(own)) =
            self.inputs.unit.origins.get(pc).copied()
        else {
            unreachable!("a returning operator is a caller record's")
        };
        let bits = self.tagged(state, destination);
        // The activation's `Return` register holds it too, as the record it names reads.
        if let Some((_, register)) = terminal {
            let base = self.values.registers_base;
            self.store_word(regions::frame(), bits, base, register_offset(register));
        }
        self.return_value(terminal.map_or(own, |(record, _)| record), bits);
    }
}

/// Continue only when `condition` is false; `fallback` otherwise.
pub(super) fn emit_js_guard_not(
    builder: &mut FunctionBuilder<'_>,
    condition: ir::Value,
    fallback: ir::Block,
) {
    let passed = builder.create_block();
    emit(builder).branch_if(condition, (fallback, &[]), (passed, &[]));
    builder.switch_to_block(passed);
}

/// A loop's entry types the function's bytecode proves: a register the loop reads but never writes,
/// whose every definition before or after the loop loads a constant that is no Number (a string,
/// a boolean, `null`), has the join of those constants' types, which the entry guards once. A
/// relation reading it is then decided by the interpreter's rule (`Lowering::decided_relation`)
/// instead of being taken for a Number comparison whose entry guard always fails.
pub(super) fn seed_constant_entries(
    instructions: &[WideInstruction],
    program: &ResidualProgram,
    (header, backedge): (usize, usize),
    initial: &mut [Type],
) {
    let inside = header..=backedge;
    let written = registers_written_in(instructions, inside.clone());
    let mut seeded = std::collections::BTreeMap::<Register, Option<Type>>::new();
    for (_, instruction) in instructions
        .iter()
        .enumerate()
        .filter(|(pc, _)| !inside.contains(pc))
    {
        let Some(register) = instruction.defined_register() else {
            continue;
        };
        if written.contains(&register) {
            continue;
        }
        let ty = constant_entry_type(program, instruction);
        let slot = seeded.entry(register).or_insert(ty);
        *slot = slot.zip(ty).map(|(left, right)| left.join(right));
    }
    for (register, ty) in seeded {
        if let (Some(ty), Some(slot)) = (ty, initial.get_mut(usize::from(register)))
            && *slot == Type::ANY
        {
            *slot = ty;
        }
    }
}
