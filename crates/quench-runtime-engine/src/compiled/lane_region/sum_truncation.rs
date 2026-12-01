use super::*;

/// The Jones trace of the static rows and trips the u-jit's residual names, when its channel is on (`lower`).
pub(super) fn trace_jones(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    function_id: u32,
    coverage: Coverage,
) {
    if quench_runtime::trace::Channel::Jones.on() {
        let (rows, trips) =
            super::super::static_loops::static_rows(program, unit, coverage.entry());
        let ops = |pcs: &[usize]| {
            pcs.iter()
                .map(|&pc| format!("{pc}:{:?}", unit.instructions[pc].op()))
                .collect::<Vec<_>>()
                .join(",")
        };
        eprintln!(
            "QUENCH_JONES tier=u-jit function={function_id} entry={} static_rows={} static_trips={} rows=[{}] trips=[{}]",
            coverage.entry(),
            rows.len(),
            trips.len(),
            ops(&rows),
            ops(&trips)
        );
    }
}

/// Whether the region is one the lowering admits: a Number region over a candidate function, a field site that is valid, and
/// a unit of records within the native limit (each refusal is declined, `lower`).
pub(super) fn admits_region(
    program: &ResidualProgram,
    function: &quench_runtime::bytecode::Function,
    unit: &super::super::lane_unit::Unit,
    completion: Completion,
    direct: &DirectSites,
    fields: &FieldSites,
) -> bool {
    let numeric = completion.numeric();
    if numeric
        && (!crate::js_compiled::function_candidate(function, program)
            || !scalar::numeric_unit(program, unit, completion != Completion::Number, direct)
            || function.params > unit.caller_registers)
    {
        return false;
    }
    if fields
        .iter()
        .flatten()
        .flatten()
        .any(|field| !field.valid())
    {
        declined("an invalid field site", usize::MAX);
        return false;
    }
    if unit.instructions.is_empty() || unit.instructions.len() > MAX_NATIVE_RECORDS {
        declined("past the native record count", usize::MAX);
        return false;
    }
    true
}

/// Whether the entry polls a fault page: none for an image body, whose back edge polls its interrupt instead, else the
/// coverage's polls where the unit has a back edge (`lower`).
pub(super) fn fault_poll_for(
    helpers: LaneHelpers,
    coverage: Coverage,
    unit: &super::super::lane_unit::Unit,
) -> bool {
    !matches!(helpers, LaneHelpers::Ahead)
        && match coverage {
            Coverage::Loop { poll, .. } => poll,
            _ => true,
        }
        && super::super::FAULT_POLL_SUPPORTED
        && quench_runtime::bytecode::back_edges_of(unit.instructions.iter().copied())
            .next()
            .is_some()
}

/// The helpers of a linked lowering, its helper table's address called once from the image (`LaneHelpers::Bound`), else
/// the helpers as they are (`lower`).
pub(super) fn linked_helpers(
    builder: &mut FunctionBuilder<'_>,
    helpers: LaneHelpers,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> LaneHelpers {
    if let LaneHelpers::Linked(symbol, narrow_table) = helpers {
        let signature = builder.import_signature(native_lane_helpers_signature(isa));
        let name = builder
            .func
            .declare_imported_user_function(ir::UserExternalName::new(
                super::super::native_object::NATIVE_FUNCTION_NAMESPACE,
                symbol,
            ));
        let target = builder.import_function(ir::ExtFuncData {
            name: ir::ExternalName::user(name),
            signature,
            colocated: false,
            patchable: false,
        });
        LaneHelpers::Bound(emit(builder).call_function(target, &[])[0], narrow_table)
    } else {
        helpers
    }
}

/// The liveness the unit's registers are summarized by: its root masks, per frame where the register file is wide (`lower`).
pub(super) fn lane_liveness<'a>(
    program: &'a ResidualProgram,
    unit: &'a super::super::lane_unit::Unit,
    function_id: u32,
) -> Liveness<'a> {
    if unit.registers > quench_runtime::compile::liveness::ROOT_MAP_REGISTERS {
        Liveness::Frames {
            caller: program.register_root_masks(function_id),
            frames: unit
                .frames
                .iter()
                .map(|frame| program.register_root_masks(frame.target.function))
                .collect(),
        }
    } else {
        Liveness::Unit(unit.register_masks(program, function_id))
    }
}

/// The callees the call at `pc` binds directly (`Vm::compile_lane_method`).
pub(super) fn direct_callees<'c>(direct: &DirectSites, pc: usize) -> Vec<&'c DirectCallee> {
    // SAFETY: the body owns its callees for as long as its code runs.
    direct
        .get(&pc)
        .map(|sites| sites.iter().map(|callee| unsafe { &**callee }).collect())
        .unwrap_or_default()
}

/// The calls the closed world proves for the call at `pc`, which an image's call reads its callee's words from
/// (`ProvenCall`): a construction takes the VM's call, as the proven callee is not a construction's.
pub(super) fn proven_arms<'p>(
    vm: VmFacts<'p>,
    pc: usize,
    site: quench_runtime::staged::Invocation,
) -> &'p [ProvenCall] {
    vm.ahead
        .and_then(|ahead| ahead.calls.get(&pc))
        .filter(|_| !site.constructs())
        .map_or(&[], Vec::as_slice)
}

/// The bits of the language set `ty` is exactly made of, over the kinds and families `conform_language` tests.
pub(super) fn language_set_bits(ty: Type) -> u16 {
    use quench_runtime::typed_ir::Languages;
    CHECKED_KINDS
        .iter()
        .copied()
        .filter(|kind| Type::language(*kind).is_subtype(ty))
        .fold(Languages::EMPTY, |set, kind| set | Languages::of(kind))
        .bits()
        | CHECKED_FAMILIES
            .iter()
            .copied()
            .filter(|family| Type::languages(*family).is_subtype(ty))
            .fold(0u16, |set, family| set | family)
}

/// The staged store of `source` to `base`'s field named by `instruction`.
pub(super) fn set_field_operation(
    instruction: WideInstruction,
    source: Register,
    base: Option<Register>,
) -> quench_runtime::staged::Operation<ir::Value, EmitProof> {
    quench_runtime::staged::Operation::SetField {
        value: source,
        base,
        atom: instruction.atom_index(),
        site: instruction.cache_site_index(),
        strict: matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::SetField { strict: true, .. })
        ),
    }
}

/// Whether `instruction` has an operator immediate and defines a plain result: neither a returning instruction nor
/// one that writes `this`.
pub(super) fn is_flagless_sum_operator(next: WideInstruction) -> bool {
    use quench_runtime::bytecode::ImmediateRole as Role;
    let operator = matches!(
        next.op().immediate_role(),
        Role::BinaryOperator | Role::AdditionOperator | Role::MultiplicationOperator
    );
    operator
        && !next.returns_from_frame()
        && !next.writes_current_this()
        && next.result_flags() == 0
}

/// Whether one of the operands is `register` and the other satisfies `other`.
pub(super) fn pairs_register(
    register: Register,
    (first, second): (Operand, Operand),
    other: impl Fn(Operand) -> bool,
) -> bool {
    (first.register_index() == Some(register) && other(second))
        || (second.register_index() == Some(register) && other(first))
}

/// The walk back from the loop `(header, back)`'s latch over its moves: the register its receiver is required in, the
/// leaders' inputs it passes through, and the PC of the first instruction that is neither a move nor a no-op.
pub(super) fn latch_chain(
    instructions: &[WideInstruction],
    leaders: &BitSet,
    (header, back): (usize, usize),
    receiver: Register,
) -> (
    Register,
    smallvec::SmallVec<[(usize, Register); INLINE_LOOP_INPUTS]>,
    Option<usize>,
) {
    let mut required = receiver;
    let mut inputs = smallvec::SmallVec::<[(usize, Register); INLINE_LOOP_INPUTS]>::new();
    inputs.push((header, receiver));
    let mut predicate = None;
    for pc in (header + 1..back).rev() {
        let instruction = instructions[pc];
        match () {
            _ if matches!(
                super::super::decoded(instruction),
                Some(quench_runtime::staged::Operation::Move { .. })
            ) && instruction.result_flags() == 0 =>
            {
                if instruction.register_a() == required {
                    required = instruction.register_b();
                }
            }
            _ if matches!(
                super::super::decoded(instruction),
                Some(quench_runtime::staged::Operation::Nop)
            ) => {}
            _ => {
                predicate = Some(pc);
                break;
            }
        }
        if leaders.contains(pc) {
            inputs.push((pc, required));
        }
    }
    (required, inputs, predicate)
}

/// The one-word test that `value` is a `kind`, where it has one: the immediates and the object and function tags.
pub(super) fn language_kind_test(
    stage: &mut super::super::object_slots::Emit<'_, '_>,
    kind: quench_runtime::ValueType,
    value: ir::Value,
) -> Option<ir::Value> {
    use quench_runtime::ValueType::{Boolean, Function, Null, Object, Undefined};
    use quench_runtime::staged::value::{
        is_boolean, is_direct_function, is_direct_object, is_null, is_undefined,
    };
    Some(match kind {
        Boolean => is_boolean(stage, value),
        Undefined => is_undefined(stage, value),
        Null => is_null(stage, value),
        Object => is_direct_object(stage, value),
        Function => is_direct_function(stage, value),
        _ => return None,
    })
}

/// Names by symbol every constant of a linking lowering's `function` that is this process's address of a process
/// static a staged op reads (`Stage::constant` of `NarrowLayout::upper_words`, the narrow decode's table): an image runs
/// where this process's addresses mean nothing, so its loader fills the symbol (`aot_image::Symbol::NarrowUpperWords`,
/// or the object's own copy of a bound lowering). One table of statics, as the stencil rows name theirs
/// (`base_region::function::name_process_statics`). A live lowering keeps the addresses.
pub(super) fn name_process_statics(function: &mut ir::Function, helpers: LaneHelpers) {
    let table = quench_runtime::value::NarrowLayout::upper_words() as u64 as i64;
    let (namespace, key) = match helpers {
        LaneHelpers::Ahead => (crate::aot_image::symbols::NARROW_WORDS_NAMESPACE, 0),
        LaneHelpers::Bound(_, symbol) => {
            (super::super::native_object::NATIVE_DATA_NAMESPACE, symbol)
        }
        _ => return,
    };
    use cranelift_codegen::cursor::Cursor;
    let mut global = None;
    let mut cursor = cranelift_codegen::cursor::FuncCursor::new(function);
    while cursor.next_block().is_some() {
        while let Some(inst) = cursor.next_inst() {
            let ir::InstructionData::UnaryImm {
                opcode: ir::Opcode::Iconst,
                imm,
            } = cursor.func.dfg.insts[inst]
            else {
                continue;
            };
            if imm.bits() != table || cursor.func.dfg.ctrl_typevar(inst) != ir::types::I64 {
                continue;
            }
            let symbol = *global.get_or_insert_with(|| {
                quench_runtime::vm::jit_backend::declare_symbol(cursor.func, namespace, key)
            });
            // The same result value and type, now the symbol's address.
            cursor.func.dfg.insts[inst] = ir::InstructionData::UnaryGlobalValue {
                opcode: ir::Opcode::SymbolValue,
                global_value: symbol,
            };
        }
    }
}

impl Lowering<'_, '_> {
    /// A bitwise operand's ToInt32 (`frame::operand_to_int32`).
    pub(super) fn operand_to_int32(
        &mut self,
        state: &mut State,
        operand: Operand,
        exit: ir::Block,
    ) -> Option<ir::Value> {
        frame::operand_to_int32(
            &mut self.builder,
            &mut self.values.registers,
            state,
            &self.inputs.program.constants,
            operand,
            exit,
        )
        .map(quench_runtime::staged::Int32::word)
    }

    /// Whether only the result's ToInt32 is read of `register`, written at `pc`: the next
    /// instruction is its one reader, a bitwise operator, which applies ToInt32 to its operands.
    /// A sum's or difference's wrapping int32 result then serves for int32 operands, and
    /// ToInt32 of its exact double for any others. Not through a further sum: ToInt32 does not
    /// commute with adding a non-integer (trunc(-3 + 0.5) differs from trunc(-3 + 2^32 + 0.5)
    /// mod 2^32), so V8 truncates chains only of int32 inputs.
    pub(super) fn truncated(&self, pc: usize, register: Register) -> bool {
        let (at, register) = self.reader(pc + 1, register);
        let Some(next) = self.inputs.unit.instructions.get(at).copied() else {
            return false;
        };
        if !quench_runtime::staged::meaning::means(
            next,
            quench_runtime::staged::meaning::Meaning::Binary,
        ) || next.returns_from_frame()
            || next.writes_current_this()
        {
            return false;
        }
        let reads = [next.operand_b(), next.operand_c()]
            .iter()
            .filter(|operand| operand.register_index() == Some(register))
            .count();
        if reads == 0 || !(next.result_register() == register || self.dead_after(at, register)) {
            return false;
        }
        let operator = next.binary_operator();
        if crate::compiled::number_bitwise(next, operator).is_some_and(|bitwise| {
            bitwise != super::super::operations::NumberBitwise::ShiftRightUnsigned
        }) {
            return true;
        }
        false
    }

    /// Whether the int32 remainder written to `register` at `pc` is read only by a sum or difference
    /// (`Add` or `Subtract`) whose own result only its ToInt32 is read of (`truncated`), and `register`
    /// is dead past that sum unless the sum writes it. ToInt32 reads a `-0` and a `0` alike, and a sum
    /// with either differs from the other in the sign of a zero only, so the remainder's sign is unread.
    pub(crate) fn truncated_sum_operand(&self, pc: usize, register: Register) -> bool {
        let (at, reader) = self.reader(pc + 1, register);
        let Some(next) = self.inputs.unit.instructions.get(at).copied() else {
            return false;
        };
        if !quench_runtime::staged::meaning::means(
            next,
            quench_runtime::staged::meaning::Meaning::Binary,
        ) || next.returns_from_frame()
            || next.writes_current_this()
            || next.result_flags() != 0
        {
            return false;
        }
        if !matches!(
            crate::compiled::number_arithmetic(next, next.binary_operator()),
            Some(
                quench_runtime::vm::operations::NumberArithmetic::Add
                    | quench_runtime::vm::operations::NumberArithmetic::Subtract
            )
        ) {
            return false;
        }
        let reads = [next.operand_b(), next.operand_c()]
            .iter()
            .filter(|operand| operand.register_index() == Some(reader))
            .count();
        reads > 0
            && (next.result_register() == reader || self.dead_after(at, reader))
            && self.truncated(at, next.result_register())
    }

    /// Whether only the ToInt32 of the int32 result written to `register` at `pc` is read: through
    /// at most `TRUNCATION_CHAIN` sums or differences with an int32 constant, into a bitwise
    /// operator (`truncated`). Each sum adds less than 2^31 to an exact integer, so a chain from a
    /// value under 2^52 keeps every double exact, and ToInt32 of an exact integer is its low 32
    /// bits: the wrapping int32 steps compute it. Only int32 constants join the chain: a
    /// non-integer would not commute with ToInt32 (`truncated`).
    pub(crate) fn truncated_through_sums(&self, pc: usize, register: Register) -> bool {
        let (mut pc, mut register) = (pc, register);
        for _ in 0..=TRUNCATION_CHAIN {
            if self.truncated(pc, register) {
                return true;
            }
            let Some(next) = self.int32_constant_sum(pc, register) else {
                return false;
            };
            (pc, register) = next;
        }
        false
    }

    /// Whether the int32 product written to `register` at `pc` is read only through its ToInt32, by
    /// a sum or difference as its next instruction whose other operand is another int32 register
    /// (`state`, the facts before `pc`, prove it int32 and the product does not write it), and then
    /// through `truncated_through_sums`. Each added int32 keeps the chain's sums exact in binary64
    /// as an int32 constant does, so the wrapping product and sum give the low 32 bits of the
    /// exact sum: its ToInt32, as `(a * 3 + i) | 0` (`int_mul`).
    pub(crate) fn truncated_through_int32_sum(
        &self,
        state: &State,
        pc: usize,
        register: Register,
    ) -> bool {
        let Some(next) = self.wrapping_sum_after(pc, register) else {
            return false;
        };
        let at = pc + 1;
        let int32_register = |operand: Operand| {
            operand
                .register_index()
                .filter(|other| *other != register)
                .is_some_and(|other| {
                    state.values[usize::from(other)]
                        .value
                        .ty
                        .is_subtype(Type::INT32)
                })
        };
        if !pairs_register(
            register,
            (next.operand_b(), next.operand_c()),
            int32_register,
        ) || !(next.result_register() == register || self.dead_after(at, register))
        {
            return false;
        }
        self.truncated_through_sums(at, next.result_register())
    }

    /// The sum or difference that is the next instruction after `pc` and reads `register`, which no other instruction
    /// reads first, where its int32 projection is wrapping.
    pub(super) fn wrapping_sum_after(
        &self,
        pc: usize,
        register: Register,
    ) -> Option<WideInstruction> {
        let (at, reader) = self.reader(pc + 1, register);
        if at != pc + 1 || reader != register {
            return None;
        }
        let next = self.inputs.unit.instructions.get(at).copied()?;
        if !quench_runtime::staged::meaning::means(
            next,
            quench_runtime::staged::meaning::Meaning::Binary,
        ) || next.returns_from_frame()
            || next.writes_current_this()
            || next.result_flags() != 0
        {
            return None;
        }
        let operation = crate::compiled::number_arithmetic(next, next.binary_operator())?;
        operation.int32_projection_is_wrapping().then_some(next)
    }

    /// The sum or difference that next reads `register`, written at `pc`, with an int32 constant
    /// as its other operand and `register` dead past it: its PC and result register.
    pub(super) fn int32_constant_sum(
        &self,
        pc: usize,
        register: Register,
    ) -> Option<(usize, Register)> {
        let (at, register) = self.reader(pc + 1, register);
        let next = self.inputs.unit.instructions.get(at).copied()?;
        if !is_flagless_sum_operator(next) {
            return None;
        }
        let operation = crate::compiled::number_arithmetic(next, next.binary_operator())?;
        if !operation.int32_projection_is_wrapping() {
            return None;
        }
        let int32_constant = |operand: Operand| {
            operand.kind() == Some(OperandKind::Constant)
                && self
                    .inputs
                    .program
                    .constants
                    .get(usize::from(operand.payload()))
                    .and_then(super::super::facts::immediate)
                    .is_some_and(super::super::facts::is_int32)
        };
        let paired = pairs_register(
            register,
            (next.operand_b(), next.operand_c()),
            int32_constant,
        );
        (paired && (next.result_register() == register || self.dead_after(at, register)))
            .then(|| (at, next.result_register()))
    }

    /// Whether `register` is dead past the instruction at `at`. An inlined callee's returning
    /// instruction is followed by its completion (`lane_unit`): moves and a jump out of the
    /// callee that share its origin, whose liveness row is the returning instruction's own. Past
    /// that completion the callee's frame is gone, so its registers are dead unless a completion
    /// move reads them.
    pub(super) fn dead_after(&self, at: usize, register: Register) -> bool {
        use super::super::lane_unit::Origin;
        let origin = self.inputs.unit.origins.get(at).copied();
        if let Some(Origin::Inlined { frame, .. }) = origin
            && self.inputs.unit.origins.get(at + 1).copied() == origin
        {
            let inlined = self.inputs.unit.frames[frame];
            let own = (inlined.base..inlined.base + inlined.registers).contains(&register);
            let mut pc = at + 1;
            while own && self.inputs.unit.origins.get(pc).copied() == origin {
                let Some(instruction) = self.inputs.unit.instructions.get(pc).copied() else {
                    return false;
                };
                if instruction.op().copies_register() {
                    if instruction.register_b() == register {
                        return false;
                    }
                } else if instruction.op().control_flow_layout()
                    == quench_runtime::bytecode::ControlFlowLayout::Jump
                {
                    let target = instruction.jump_target() as usize;
                    let leaves = !matches!(self.inputs.unit.origins.get(target).copied(), Some(Origin::Inlined { frame: to, .. }) if to == frame);
                    return leaves;
                } else {
                    return false;
                }
                pc += 1;
            }
        }
        !self.is_live(at + 1, register)
    }

    /// Where `register` at `at` is next read, past an inlined completion's move and jump (`lane_unit`).
    pub(super) fn reader(&self, at: usize, register: Register) -> (usize, Register) {
        let instruction = |at: usize| self.inputs.unit.instructions.get(at).copied();
        let (at, register) = match instruction(at) {
            Some(moved)
                if moved.op().copies_register()
                    && moved.register_b() == register
                    && !self.is_live(at + 1, register) =>
            {
                (at + 1, moved.result_register())
            }
            _ => (at, register),
        };
        match instruction(at) {
            Some(jump)
                if jump.op().control_flow_layout()
                    == quench_runtime::bytecode::ControlFlowLayout::Jump =>
            {
                (jump.jump_target() as usize, register)
            }
            _ => (at, register),
        }
    }

    /// `state` past a join with `incoming`: each register's facts as both paths prove them.
    /// A join no verified fact describes invalidates the region.
    pub(super) fn join_states(&mut self, state: &mut State, incoming: &State, pc: usize) {
        // A kept receiver never reaches a join: the block that would carry it allocates it.
        if !state.virtuals.is_empty() || !incoming.virtuals.is_empty() {
            self.flow.valid = false;
            declined("a kept receiver reaches a join", pc);
        }
        state.join_proofs(incoming);
        for (index, incoming) in incoming.values.iter().copied().enumerate() {
            if state.values[index] != incoming && !self.join_register(state, index, incoming, pc) {
                return;
            }
        }
    }

    /// The tagged view a join of `current` and `incoming` keeps: the same view, else a variable where both views are
    /// current and the join is tagged or a later use reads the tagged view, else none.
    fn joined_tagged_view(
        &mut self,
        current: RegisterFact,
        incoming: RegisterFact,
        representation: Representation,
        (index, pc): (usize, usize),
    ) -> TaggedView {
        if current.tagged == incoming.tagged {
            current.tagged
        } else if current.tagged.current()
            && incoming.tagged.current()
            && (representation == Representation::Tagged
                || self.demand_from(pc + 1, index).tagged())
        {
            TaggedView::Variable
        } else {
            TaggedView::Unavailable
        }
    }

    /// The fact of register `index` past a join of `state`'s with the `incoming` one that differs. Whether a fact
    /// describes the join; where none does, the region is invalid.
    pub(super) fn join_register(
        &mut self,
        state: &mut State,
        index: usize,
        incoming: RegisterFact,
        pc: usize,
    ) -> bool {
        let current = state.values[index];
        let representation = if current.value.representation == incoming.value.representation {
            current.value.representation
        } else {
            self.flow.valid &= current.tagged.current() && incoming.tagged.current();
            Representation::Tagged
        };
        let Some(mut fact) = RegisterFact::admit(Fact {
            ty: current.value.ty.join(incoming.value.ty),
            representation,
            binding: BindingTime::Dynamic,
            proof: Proof::Definition,
            projection: Projection::Exact,
        }) else {
            self.flow.valid = false;
            declined("a join no fact describes", pc);
            return false;
        };
        // A tagged view no later use reads is dropped (`demand`): a leave rebuilds it from the unboxed view.
        fact.tagged = self.joined_tagged_view(current, incoming, representation, (index, pc));
        state.values[index] = fact;
        true
    }

    /// The ToInt32 of `number` (`emit_number_to_int32`).
    pub(super) fn number_to_int32(&mut self, number: ir::Value, exit: ir::Block) -> ir::Value {
        super::super::emit_number_to_int32(&mut self.builder, number, exit)
    }

    /// `register`'s int32 view (`Registers::int`).
    pub(super) fn int_var(&mut self, register: usize) -> Variable {
        frame::register_int(&mut self.builder, &mut self.values.registers, register)
    }

    /// `register`'s float64 view (`Registers::float`).
    pub(super) fn float_var(&mut self, register: usize) -> Variable {
        frame::register_float(&mut self.builder, &mut self.values.registers, register)
    }

    /// Leaves with `word`: a lane body stops with it as its result word (`stop`); a static
    /// typed region returns it as the source PC its canonical code continues at.
    pub(super) fn return_at(&mut self, word: u64) {
        match self.analysis.completion {
            Completion::Body => {
                let word = self.raw_const(Lane::I64, word as i64);
                let stop = self.analysis.stop;
                self.goto(stop, &[word]);
            }
            Completion::Number | Completion::Scalar(_) => {
                let miss = self.raw_const(Lane::I32, NUMBER_ENTRY_MISS);
                let no_word = self.raw_const(Lane::I64, 0);
                self.leave(&[miss, no_word]);
            }
        }
    }

    /// A Number return of `register`: the staged return, after the interrupt check and the
    /// type proof the lane keeps (a register not proved Number invalidates the region).
    pub(super) fn return_number(&mut self, state: &mut State, register: Register, pc: u32) {
        self.flow.finishes = true;
        if !state.values[usize::from(register)]
            .value
            .ty
            .is_subtype(Type::NUMBER)
        {
            self.flow.valid = false;
            declined("a number return of a non-number", pc as usize);
            self.return_at(0);
            return;
        }
        self.interrupt_check(state, pc);
        let exit = self.guard_exit(state, pc);
        self.step(
            state,
            frame::Edges::ValueGuarded { miss: exit },
            quench_runtime::staged::Operation::Return { source: register },
        );
    }

    /// The join of the types the body's own activation returns, from the facts at each return
    /// (`TypeSummary::result`). A return of the function's own record (`Origin::Caller`) returns the
    /// value its `Return` names, typed before it, or the result an operator flagged to return defines,
    /// typed after it. A return the facts do not type joins `ANY`; a body that never returns natively is `ANY`.
    pub(super) fn returned_type(
        &self,
        instructions: &[WideInstruction],
        leaders: &BitSet,
        written: &dyn Fn(WideInstruction) -> super::super::facts::Writes,
    ) -> Type {
        let native_calls = self.analysis.native_calls;
        let mut defined: Vec<Option<Type>> = vec![None; instructions.len()];
        self.analysis.facts.for_each_definition(
            instructions,
            leaders,
            &self.inputs.program.constants,
            written,
            native_calls,
            0..=instructions.len().saturating_sub(1),
            |pc, register, ty| {
                if register == instructions[pc].result_register() {
                    defined[pc] = Some(ty);
                }
            },
        );
        let mut returned = Type::NEVER;
        for (pc, instruction) in instructions.iter().enumerate() {
            if !matches!(
                self.inputs.unit.origins.get(pc),
                Some(super::super::lane_unit::Origin::Caller(_))
            ) {
                continue;
            }
            let ty = match crate::compiled::decoded(instruction) {
                Some(quench_runtime::staged::Operation::Return { source }) => {
                    self.analysis.facts.before(
                        pc,
                        source,
                        instructions,
                        leaders,
                        &self.inputs.program.constants,
                        written,
                        native_calls,
                    )
                }
                _ if instruction.returns_from_frame() => defined[pc].unwrap_or(Type::ANY),
                _ => continue,
            };
            returned = returned.join(ty);
        }
        if returned == Type::NEVER {
            Type::ANY
        } else {
            returned
        }
    }

    /// The semantic join selects one ABI format for every successful return.
    /// Guards and termination leave without publishing a result.
    pub(super) fn finish_number_returns(&mut self) -> NativeNumberResult {
        let ty = self
            .effects
            .number_returns
            .iter()
            .fold(Type::NEVER, |ty, returned| ty.join(returned.fact.ty));
        let format = if ty != Type::NEVER && ty.is_subtype(Type::INT32) {
            NativeNumberResult::Int32
        } else {
            NativeNumberResult::Float64
        };
        for returned in std::mem::take(&mut self.effects.number_returns) {
            self.builder.switch_to_block(returned.block);
            let value = self.builder.block_params(returned.block)[0];
            let value = match (format, returned.fact.representation) {
                (NativeNumberResult::Int32, representation) => {
                    let integer = match representation {
                        Representation::Int32 => value,
                        Representation::Float64 => {
                            self.raw_unary(Unary::ToSignedSaturating(Lane::I32), value)
                        }
                        Representation::Int64 | Representation::Tagged => {
                            unreachable!("typed numeric return")
                        }
                    };
                    self.raw_unary(Unary::ZeroExtend(Lane::I64), integer)
                }
                (NativeNumberResult::Float64, Representation::Int32) => {
                    let number = self.raw_unary(Unary::FromSigned(Lane::F64), value);
                    self.raw_unary(Unary::Bitcast(Lane::I64), number)
                }
                (NativeNumberResult::Float64, Representation::Float64) => {
                    self.raw_unary(Unary::Bitcast(Lane::I64), value)
                }
                (_, Representation::Int64 | Representation::Tagged) => {
                    unreachable!("typed numeric return")
                }
            };
            let success = self.raw_const(Lane::I32, 0);
            self.leave(&[success, value]);
        }
        format
    }

    /// The receiver bits a run starts with: a body entry's word, which its driver passes (a lane
    /// body's caller, the OSR region's `entry_protocol` descriptor, the AOT trampoline); a scalar
    /// entry, which takes none, reads its window's header.
    pub(super) fn entry_receiver_bits(&mut self) -> ir::Value {
        if self.analysis.completion == Completion::Body {
            return self.values.entry_words.0;
        }
        let window = self.loop_window();
        emit_frame_word(
            &mut self.builder,
            window,
            quench_runtime::staged::frame::CONTEXT_THIS,
        )
    }

    /// The running activation's dense capture slots (address, count): a lane body's caller
    /// packs them in the entry's word (`entry_cell::capture_word`), a loop region reads its window's header.
    pub(super) fn entry_capture_words(&mut self) -> (ir::Value, ir::Value, ir::Value) {
        let word = if self.body_entry() {
            self.values.entry_words.1
        } else {
            let window = self.loop_window();
            emit_frame_word(
                &mut self.builder,
                window,
                quench_runtime::staged::frame::CONTEXT_BODY,
            )
        };
        let (values, len) = self.capture_slots_of(word);
        (
            values,
            len,
            self.raw_binary_imm(
                Binary::And,
                word,
                quench_bjit::shared_words::CAPTURE_STORES_BIT as i64,
            ),
        )
    }

    /// The window a loop region runs in: its payload's register file, whose header holds its receiver and captures word.
    pub(super) fn loop_window(&mut self) -> ir::Value {
        emit_js_payload_word(
            &mut self.builder,
            self.values.payload,
            std::mem::offset_of!(JsStepDispatch, native_registers),
        )
    }
}
