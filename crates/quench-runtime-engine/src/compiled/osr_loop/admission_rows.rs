//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;

/// A loaded value's role: boxed where its register is tagged, else the number it defines.
pub(crate) fn admit_loaded(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    if tagged.contains(&instruction.result_register()) {
        admission.tagged(instruction.result_register())
    } else {
        admission.result(instruction).map(drop)
    }
}
pub(crate) fn admit(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    constants: &[Value],
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    match admit_value_row(admission, instruction, tagged) {
        Some(admitted) => admitted,
        None => match admit_object_row(
            admission,
            instruction,
            tagged,
            defined_registers,
            dynamic_arrays,
        ) {
            Some(admitted) => admitted,
            None => admit_control_row(admission, instruction, constants, tagged),
        },
    }
}

/// Admits a value row (constant loads, moves, capture reads, Number arithmetic, conversions, increments and unary operators),
/// or `None` where the instruction is none of them.
pub(crate) fn admit_value_row(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<Option<()>> {
    match instruction.op() {
        opcode if quench_runtime::staged::loads_constant(opcode) => {
            Some(admit_constant_load(admission, instruction, tagged))
        }
        _ if is_move_row(instruction) => Some(admit_move(admission, instruction, tagged)),
        opcode if quench_runtime::staged::reads_capture(opcode) => {
            Some(admit_capture_read(admission, instruction, tagged))
        }
        opcode if quench_runtime::staged::computes_arithmetic(opcode) => {
            Some(admit_arithmetic(admission, instruction))
        }
        opcode if quench_runtime::staged::converts_numeric(opcode) => {
            Some(admit_number_result(admission, instruction))
        }
        opcode if quench_runtime::staged::increments(opcode) => {
            Some(admit_increment(admission, instruction))
        }
        opcode if quench_runtime::staged::computes_unary(opcode) => {
            Some(admit_unary(admission, instruction, tagged))
        }
        _ => None,
    }
}

pub(crate) fn admit_constant_load(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    let index = instruction.constant_index();
    if tagged.contains(&instruction.result_register()) {
        admission.any_constant(index)?;
        admission.tagged(instruction.result_register())?;
    } else {
        admission.constant(index)?;
        admission.result(instruction)?;
    }
    Some(())
}

pub(crate) fn admit_move(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    if tagged.contains(&instruction.result_register()) {
        admission.tagged(instruction.result_register())?;
        admission.tagged(instruction.register_b())?;
    } else {
        admission.result(instruction)?;
        admission.number(instruction.register_b())?;
    }
    Some(())
}

pub(crate) fn admit_capture_read(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    (instruction.capture_depth() == 0 && instruction.result_flags() == 0).then_some(())?;
    admit_loaded(admission, instruction, tagged)?;
    let slot = instruction.capture_slot();
    if !admission.captures.contains(&slot) {
        admission.captures.push(slot);
    }
    Some(())
}

pub(crate) fn admit_arithmetic(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
) -> Option<()> {
    if number_comparison(instruction).is_some() {
        (instruction.result_flags() == 0).then_some(())?;
        admission.tagged(instruction.result_register())?;
    } else {
        arithmetic(instruction, instruction.binary_operator())?;
        admission.result(instruction)?;
    }
    admission.source(instruction.operand_b())?;
    admission.source(instruction.operand_c())?;
    Some(())
}

pub(crate) fn admit_number_result(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
) -> Option<()> {
    admission.result(instruction)?;
    admission.number(instruction.register_b())?;
    Some(())
}

pub(crate) fn admit_increment(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
) -> Option<()> {
    instruction.boolean_flag()?;
    admission.result(instruction)?;
    admission.number(instruction.register_b())?;
    Some(())
}

pub(crate) fn admit_unary(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    if reads_type(instruction) && tagged.contains(&instruction.result_register()) {
        admission.tagged(instruction.result_register())?;
        admission.tagged(instruction.register_b())?;
    } else {
        unary(instruction, instruction.unary_operator())?;
        admission.result(instruction)?;
        admission.number(instruction.register_b())?;
    }
    Some(())
}

/// Admits an object row (coercions, element and field reads and writes, binding and name reads, allocations and environment
/// reads), or `None` where the instruction is none of them.
pub(crate) fn admit_object_row(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<Option<()>> {
    match instruction.op() {
        // An array the entry guard proved is an object passes.
        opcode if quench_runtime::staged::requires_object_coercible(opcode) => {
            Some(admit_coercible(admission, instruction, dynamic_arrays))
        }
        opcode if quench_runtime::staged::reads_element(opcode) => Some(admit_element_read(
            admission,
            instruction,
            tagged,
            dynamic_arrays,
        )),
        // Its field is the region's (`LoopRegion::field_reads`).
        opcode if quench_runtime::staged::reads_named_field(opcode) => {
            Some(admit_loaded(admission, instruction, tagged))
        }
        _ => admit_store_row(
            admission,
            instruction,
            tagged,
            defined_registers,
            dynamic_arrays,
        ),
    }
}

/// Admits a store row (an element write, a field store, a binding's store), or else the name, allocation and
/// environment rows (`admit_name_or_allocation_row`); `None` where the instruction is none of them.
fn admit_store_row(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<Option<()>> {
    match instruction.op() {
        // A tagged value is stored as the lane's element store takes it. A value the loop does not define is an
        // unchanged entry value, which may be any tagged value (`admit_stored`), as a field store's is.
        opcode if quench_runtime::staged::writes_element(opcode) => Some(admit_element_write(
            admission,
            instruction,
            tagged,
            defined_registers,
            dynamic_arrays,
        )),
        _ if admitted_store(instruction) => Some(admit_field_store(
            admission,
            instruction,
            tagged,
            defined_registers,
        )),
        // A capture's or global's store runs as the binding's own (`Lowering::global_cell`), and a binding it does not take
        // leaves; the entry snapshot holds no slot the region stores (`stored_captures`).
        _ if stores_binding(instruction) => Some(admit_binding_store(
            admission,
            instruction,
            tagged,
            defined_registers,
        )),
        _ => admit_name_or_allocation_row(admission, instruction, tagged),
    }
}

/// Admits a name read, an allocation, a defined array element or an environment slot's read, or `None` where the instruction is
/// none of them.
pub(crate) fn admit_name_or_allocation_row(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<Option<()>> {
    match instruction.op() {
        // A global binding's read (`Vm::global_reads_in_lane`), a Number where arithmetic reads it.
        opcode if quench_runtime::staged::reads_name(opcode) => {
            Some(admit_name_read(admission, instruction, tagged))
        }
        // A literal or construction allocates without collecting, a due collection leaving
        // first; its arguments and elements pass boxed.
        _ if instruction.op().allocates() => Some(admit_allocation(admission, instruction)),
        // Its literal's allocation writes it (`Allocation::ArrayOf`).
        opcode if quench_runtime::staged::defines_array_element(opcode) => Some(Some(())),
        opcode if quench_runtime::staged::reads_environment_slot(opcode) => {
            Some(admit_environment_read(admission, instruction, tagged))
        }
        _ => None,
    }
}

pub(crate) fn admit_coercible(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    if !dynamic_arrays.contains(&instruction.register_b()) {
        admission.array(instruction.register_b(), false)?;
    }
    Some(())
}

pub(crate) fn admit_element_read(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    admit_loaded(admission, instruction, tagged)?;
    let base = instruction.operand_b().register_index()?;
    // A dynamic array takes no register role (`LoopRegion::dynamic_arrays`).
    if !dynamic_arrays.contains(&base) {
        admission.array(base, false)?;
    }
    admission.source(instruction.operand_c())?;
    Some(())
}

pub(crate) fn admit_element_write(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    admit_stored(
        admission,
        instruction.register_a(),
        tagged,
        defined_registers,
    )?;
    if !dynamic_arrays.contains(&instruction.register_b()) {
        admission.array(instruction.register_b(), true)?;
    }
    admission.number(instruction.register_c())?;
    Some(())
}

pub(crate) fn admit_field_store(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    let value_register = instruction.register_a();
    // An unchanged entry value can be any tagged value. The VM logs a register
    // receiver in the generational barrier before native writes begin.
    admit_stored(admission, value_register, tagged, defined_registers)?;
    if let Some(receiver) = instruction.field_store_register() {
        admission.tagged(receiver)?;
    }
    Some(())
}

pub(crate) fn admit_name_read(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    (instruction.result_flags() == 0).then_some(())?;
    admit_loaded(admission, instruction, tagged)?;
    Some(())
}

pub(crate) fn admit_allocation(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
) -> Option<()> {
    (instruction.result_flags() == 0).then_some(())?;
    admission.tagged(instruction.result_register())?;
    Some(())
}

pub(crate) fn admit_environment_read(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    if instruction.result_flags() != 0
        || instruction.returns_from_frame()
        || instruction.numeric_local_target().is_some()
    {
        return None;
    }
    admit_loaded(admission, instruction, tagged)?;
    Some(())
}

/// Admits a control row: the instructions the interpreter runs at their exact PC, jumps and returns, a comparison jump and
/// a truthiness test. Any other instruction is rejected.
pub(crate) fn admit_control_row(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    constants: &[Value],
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    match instruction.op() {
        // The interpreter runs every other instruction at its exact PC, with the whole state
        // written back (binding lookup, calls, allocation, GC, throws).
        _ if exits_before_effects(instruction) => Some(()),
        // A return leaves the loop: the lane resumes at it with the state written back, and
        // runs it.
        opcode
            if quench_runtime::staged::returns(opcode) || quench_runtime::staged::jumps(opcode) =>
        {
            Some(())
        }
        _ if comparison_jump(instruction) => {
            admit_comparison(admission, instruction, constants, tagged)
        }
        _ if is_truthiness_row(instruction) => admit_truthiness(admission, instruction, tagged),
        _ => None,
    }
}

/// Admits a comparison jump: an identity or strict constant test admits its tagged operand, an (in)equality of tagged values
/// boxes its Number operand, and any other comparison admits its operands as sources.
pub(crate) fn admit_comparison(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    constants: &[Value],
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    if let Some(branch) = identity_branch(instruction, constants) {
        admission.tagged(branch.register)?;
    } else if let Some((register, constant)) =
        tagged_constant_compare(instruction, constants, tagged)
    {
        admission.tagged(register)?;
        admission.constant(constant)?;
    } else if let Some((register, constant)) = strict_constant_test(instruction, constants) {
        admission.tagged(register)?;
        admission.any_constant(constant)?;
    } else if let Some((left, right)) = tagged_equality(instruction, tagged, admission) {
        // An (in)equality of tagged values, which boxes a Number operand.
        for register in [left, right] {
            if !matches!(
                admission.roles.get(&register),
                Some(Role::Scalar(Representation::Float64))
            ) {
                admission.tagged(register)?;
            }
        }
    } else {
        admission.source(instruction.operand_b())?;
        admission.source(instruction.operand_c())?;
    }
    Some(())
}

/// A strict or equality comparison of a tagged register with a Number constant: the register and the constant's index.
pub(crate) fn tagged_constant_compare(
    instruction: WideInstruction,
    constants: &[Value],
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<(Register, usize)> {
    match (
        instruction.operand_b().kind(),
        instruction.operand_c().kind(),
    ) {
        (Some(OperandKind::Register), Some(OperandKind::Constant)) => Some((
            instruction.operand_b().payload(),
            usize::from(instruction.operand_c().payload()),
        )),
        (Some(OperandKind::Constant), Some(OperandKind::Register)) => Some((
            instruction.operand_c().payload(),
            usize::from(instruction.operand_b().payload()),
        )),
        _ => None,
    }
    .filter(|(register, constant)| {
        quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())
            .is_some_and(|(strict, _)| strict)
            && tagged.contains(register)
            && constants
                .get(*constant)
                .and_then(|value| value.as_number())
                .is_some()
    })
}

/// The two registers of an (in)equality whose either operand is tagged (or a Number held boxed), where both are registers.
pub(crate) fn tagged_equality(
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    admission: &Admission<'_>,
) -> Option<(Register, Register)> {
    let (Some(left), Some(right)) = (
        instruction.operand_b().register_index(),
        instruction.operand_c().register_index(),
    ) else {
        return None;
    };
    (quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())
        .is_some()
        && [left, right].iter().any(|register| {
            tagged.contains(register)
                || matches!(
                    admission.roles.get(register),
                    Some(Role::Scalar(Representation::Tagged))
                )
        }))
    .then_some((left, right))
}

pub(crate) fn admit_truthiness(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    let register = instruction.register_a();
    // A tagged value's truthiness is decided natively where the value alone
    // decides it; any other value exits.
    if tagged.contains(&register) {
        admission.tagged(register)?;
    } else {
        admission.number(register)?;
    }
    Some(())
}
