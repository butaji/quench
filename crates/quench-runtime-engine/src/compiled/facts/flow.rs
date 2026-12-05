use super::*;

/// The flow of a constant load: it types its result register with the constant's type, and falls through.
pub(super) fn constant_load_flow(
    types: &mut [Type],
    instruction: WideInstruction,
    constants: &[Constant],
) -> Flow {
    let ty = constants
        .get(instruction.constant_index())
        .map_or(Type::ANY, constant_type);
    set(types, instruction.result_register(), ty);
    Flow::Next
}

/// Applies `instruction` to `types`; returns where control goes next. A call continues where
/// the region makes native calls (`native_calls`), past which no object keeps its shape.
// HAND-WRITTEN [Operation CompareJump; dispatches per opcode or row]
// Why: matches CompareJump to fold nullish comparisons and route the rest, deciding by hand which row kind the flow takes.
// Delete by: a flow query on the staged row (staged/flow.rs) decides the edge for CompareJump, replacing this match.
pub(super) fn transfer(
    types: &mut [Type],
    instruction: WideInstruction,
    operation: Option<&Operation<u64, ()>>,
    constants: &[Constant],
    written: &dyn Fn(WideInstruction) -> Writes,
    native_calls: bool,
) -> Flow {
    if quench_runtime::staged::loads_constant(instruction.op()) {
        return constant_load_flow(types, instruction, constants);
    }
    // A comparison jump: a nullish test of it folds to its edge (`nullish_comparison`).
    let compares = quench_runtime::staged::meaning_facts::is_compare_jump_operation(operation);
    if let Some(flow) = value_flow(types, instruction, constants, operation) {
        return flow;
    }
    match operation {
        _ if super::super::meaning_compiled::is_numeric_binary(instruction) => {
            binary::numeric_binary(types, instruction, constants, written)
        }
        _ if compares
            && super::super::nullish_comparison(constants, instruction, |register| {
                register_type(types, register)
            })
            .is_some() =>
        {
            Flow::To(instruction.jump_target() as usize)
        }
        _ if compares => compare_jump(types, instruction, constants),
        _ => untracked_flow(types, instruction, operation, written, native_calls),
    }
}

/// The type a register holds in `types`, `Type::ANY` past the tracked registers.
fn register_type(types: &[Type], register: impl Into<usize>) -> Type {
    types.get(register.into()).copied().unwrap_or(Type::ANY)
}

/// The flow of an instruction that loads a constant, copies a register or steps an integer, or
/// `None` for any other.
// HAND-WRITTEN [Operation LoadConst; Operation Move; Operation Number; dispatches per opcode or row]
// Why: matches LoadConst, Move and Number rows to set the result type, instead of a per-operation type transfer.
// Delete by: a type transfer query on the staged row (staged/flow.rs) returns the result type for each of these rows.
pub(super) fn value_flow(
    types: &mut [Type],
    instruction: WideInstruction,
    constants: &[Constant],
    operation: Option<&Operation<u64, ()>>,
) -> Option<Flow> {
    if quench_runtime::staged::meaning_facts::is_load_const_operation(operation) {
        let ty = constants
            .get(instruction.constant_index())
            .map_or(Type::ANY, constant_type);
        set(types, instruction.result_register(), ty);
        return Some(Flow::Next);
    }
    if quench_runtime::staged::meaning_facts::is_move_operation(operation) {
        let source = types
            .get(usize::from(instruction.register_b()))
            .copied()
            .unwrap_or(Type::ANY);
        set(types, instruction.result_register(), source);
        return Some(Flow::Next);
    }
    // A dense switch's case slot: an int32 from 0 to its count, or the operand leaves.
    if let Some(destination) =
        quench_runtime::staged::meaning_facts::int_case_destination(operation)
    {
        set(types, destination, Type::INT32);
        return Some(Flow::Next);
    }
    if quench_runtime::staged::meaning_facts::is_number_inc_dec_operation(operation) {
        // The operand is proved int32 or the instruction leaves.
        ranges::step(types, instruction);
        return Some(Flow::Next);
    }
    None
}

/// The flow of a comparison jump, with the operands it proves Numbers when they are relations.
pub(super) fn compare_jump(
    types: &mut [Type],
    instruction: WideInstruction,
    constants: &[Constant],
) -> Flow {
    // An equality, loose or strict, and `instanceof` decide operands of any type
    // (`lane_region::relation`: two objects compare by identity) and prove nothing of
    // them; every other relation compares Numbers.
    let operands = [instruction.operand_b(), instruction.operand_c()];
    let operand_types = operands.map(|operand| {
        operand_type(constants, operand, |register| {
            types
                .get(usize::from(register))
                .copied()
                .unwrap_or(Type::ANY)
        })
    });
    let operator = instruction.binary_operator_field();
    // So does a relation with an operand known to hold no Number (`numberless`), which
    // the lane decides by the interpreter's rule (`Lowering::decided_relation`).
    let numeric = quench_runtime::vm::operations::NumberRelation::from_operator(operator).is_some()
        && quench_runtime::vm::operations::equality_operator(operator).is_none()
        && !operand_types.iter().any(|ty| numberless(*ty));
    if numeric && !operand_types.iter().all(|ty| ty.is_subtype(Type::INT32)) {
        prove_number(types, operands);
    }
    Flow::To(instruction.jump_target() as usize)
}

/// The flow of an instruction the typed analysis does not model: the registers it writes are
/// unknown, and the shapes it may change are forgotten.
// HAND-WRITTEN [Operation ElementRead; Operation ElementReadOperand; Operation ElementWrite; Operation GetField; Operation LoadCapture; Operation LoadThis; Operation SetField; dispatches per opcode or row]
// Why: names each element, field, capture and this row to decide which shapes an unmodeled instruction keeps, by opcode.
// Delete by: a shape effect query on the staged row (staged/effects.rs) answers keep or forget, and this list of rows goes.
pub(super) fn untracked_flow(
    types: &mut [Type],
    instruction: WideInstruction,
    operation: Option<&Operation<u64, ()>>,
    written: &dyn Fn(WideInstruction) -> Writes,
    native_calls: bool,
) -> Flow {
    let op = instruction.op();
    for register in written(instruction) {
        set(types, register, Type::ANY);
    }
    match op.control_flow_layout() {
        // Any call, a construction's included (`Lowering::construct`): its result is
        // written above, and no object keeps its shape past it.
        ControlFlowLayout::Call if native_calls => forget_shapes(types, true),
        // An instruction the analysis does not model continues with the registers it
        // writes unknown, and with no object shape kept unless it cannot change one: the
        // code after it is typed whether the lowering runs it natively or leaves at it.
        ControlFlowLayout::Fallthrough => {
            forget_shapes(types, fallthrough_forgets_shapes(instruction, operation))
        }
        ControlFlowLayout::Jump | ControlFlowLayout::ConditionalJump => {
            Flow::To(instruction.jump_target() as usize)
        }
        ControlFlowLayout::BranchTable => Flow::Table,
        _ => Flow::Leaves,
    }
}

/// Whether a fallthrough instruction the analysis does not model may change an object's shape: a field read or write
/// does not, nor does a nop, a `this` or capture load, or an element access of a frame local's base.
fn fallthrough_forgets_shapes(
    instruction: WideInstruction,
    operation: Option<&Operation<u64, ()>>,
) -> bool {
    !quench_runtime::staged::meaning_facts::is_field_operation(operation)
        && !(Operation::<u64, ()>::is_nop(instruction)
            // merge: HEAD keeps an element read of a frame local's base (`ElementReadOperand`) too.
            || quench_runtime::staged::meaning_facts::keeps_object_shape_operation(operation))
}

/// Continues the analysis past an instruction that may change an object's shape (`forget`): no
/// register keeps a shape.
pub(super) fn forget_shapes(types: &mut [Type], forget: bool) -> Flow {
    if forget {
        for ty in types.iter_mut() {
            *ty = ty.without_object_shape();
        }
    }
    Flow::Next
}

/// The transfer of a ToNumeric or a Number's unary operator, whose operand is a Number or whose
/// instruction leaves (`Lowering::instruction`, `Lowering::unary`); `None` for any other.
// HAND-WRITTEN [Operation Number; Operation RequireObjectCoercible; dispatches per opcode or row]
// Why: matches Number and RequireObjectCoercible rows to pick the unary transfer, deciding per opcode what the row proves.
// Delete by: a unary transfer query on the staged row (staged/flow.rs) replaces this match and its per-opcode arms.
pub(super) fn unary_transfer(
    types: &mut [Type],
    instruction: WideInstruction,
    operation: Option<&Operation<u64, ()>>,
) -> Option<Flow> {
    let op = instruction.op();
    match operation {
        // A Number is its own ToNumeric; an untyped operand is taken for an int32 and tested once.
        _ if quench_runtime::staged::meaning_facts::is_to_numeric_operation(operation)
            && !instruction.returns_from_frame() =>
        {
            Some(to_numeric_transfer(types, instruction))
        }
        _ if super::super::meaning_compiled::is_unary(instruction)
            && instruction.result_flags() == 0
            && !instruction.writes_current_this()
            && super::super::meaning_compiled::is_numeric_unary(instruction)
            && quench_runtime::vm::operations::NumberUnary::from_js_instruction(
                op,
                instruction.unary_operator(),
            )
            .is_some() =>
        {
            Some(numeric_unary_transfer(types, instruction))
        }
        // A null or undefined operand leaves; the operand's type is unchanged.
        _ if quench_runtime::staged::meaning_facts::is_require_object_coercible_operation(
            operation,
        ) =>
        {
            Some(Flow::Next)
        }
        _ => None,
    }
}

/// The types of a ToNumeric's operand and result: the operand's own type when it is a Number, else
/// an int32.
pub(super) fn to_numeric_transfer(types: &mut [Type], instruction: WideInstruction) -> Flow {
    let source = types
        .get(usize::from(instruction.register_b()))
        .copied()
        .unwrap_or(Type::ANY);
    let ty = if source.is_subtype(Type::NUMBER) {
        source
    } else {
        Type::INT32
    };
    set(types, instruction.register_b(), ty);
    set(types, instruction.result_register(), ty);
    Flow::Next
}

/// The types of a numeric unary operator's operand and result: a Number.
pub(super) fn numeric_unary_transfer(types: &mut [Type], instruction: WideInstruction) -> Flow {
    let source = instruction.register_b();
    if !types
        .get(usize::from(source))
        .is_some_and(|ty| ty.is_subtype(Type::NUMBER))
    {
        set(types, source, Type::NUMBER);
    }
    set(types, instruction.result_register(), Type::NUMBER);
    Flow::Next
}
