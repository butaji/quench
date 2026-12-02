//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;

/// Whether `instruction` is a comparison branch (`JumpBinaryFalse`), by its staged decode.
pub(crate) fn comparison_jump(instruction: WideInstruction) -> bool {
    // merge: kept as a helper because several admission arms test it; it now asks the staged query.
    quench_runtime::staged::compare_jump(instruction.op())
}

/// A nullish comparison branch that can be emitted from the tagged value word. Strict
/// identity compares one constant. Loose equality against null or undefined matches either
/// nullish value; Abstract Equality does not coerce an object when the other operand is null.
pub(crate) fn identity_branch(
    instruction: WideInstruction,
    constants: &[Value],
) -> Option<IdentityBranch> {
    if !quench_runtime::staged::compare_jump(instruction.op()) {
        return None;
    }
    quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())?;
    let (register, constant) = match (
        instruction.operand_b().kind()?,
        instruction.operand_c().kind()?,
    ) {
        (OperandKind::Register, OperandKind::Constant) => (
            instruction.operand_b().payload(),
            *constants.get(usize::from(instruction.operand_c().payload()))?,
        ),
        (OperandKind::Constant, OperandKind::Register) => (
            instruction.operand_c().payload(),
            *constants.get(usize::from(instruction.operand_b().payload()))?,
        ),
        _ => return None,
    };
    let nullish_constant = constant.is_null() || constant.is_undefined();
    nullish_constant.then_some(IdentityBranch { register })
}

/// The register and constant index of a strict (in)equality jump of a register and a constant that is
/// no Number (`=== "o"`): the value a string the region compares holds by its identity or its units,
/// which its tagged word carries (`admit`, `tagged_registers_with_failure`).
pub(crate) fn strict_constant_test(
    instruction: WideInstruction,
    constants: &[Value],
) -> Option<(Register, usize)> {
    if !comparison_jump(instruction)
        || !quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())
            .is_some_and(|(strict, _)| strict)
    {
        return None;
    }
    let (register, index) = match (
        instruction.operand_b().kind()?,
        instruction.operand_c().kind()?,
    ) {
        (OperandKind::Register, OperandKind::Constant) => (
            instruction.operand_b().payload(),
            instruction.operand_c().payload(),
        ),
        (OperandKind::Constant, OperandKind::Register) => (
            instruction.operand_c().payload(),
            instruction.operand_b().payload(),
        ),
        _ => return None,
    };
    let index = usize::from(index);
    constants
        .get(index)?
        .as_number()
        .is_none()
        .then_some((register, index))
}

/// Whether `register` has definitions in `instructions` and every one is a `load`, which may
/// give an object, or a move of a register only such loads define (`const p = a[i]; p.x`: the
/// element read's register reaches the receiver through a `Move`) or of an entry value.
pub(crate) fn loads_alone_define(
    instructions: &[WideInstruction],
    register: Register,
    load: fn(WideInstruction) -> bool,
) -> bool {
    loads_define(instructions, register, load, &mut Vec::new())
}

/// `loads_alone_define`, through the moves not yet `followed`.
// HAND-WRITTEN [Operation Move]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn loads_define(
    instructions: &[WideInstruction],
    register: Register,
    load: fn(WideInstruction) -> bool,
    followed: &mut Vec<Register>,
) -> bool {
    if followed.contains(&register) {
        return false;
    }
    followed.push(register);
    let mut definitions = instructions
        .iter()
        .filter(|candidate| candidate.defined_register() == Some(register))
        .peekable();
    definitions.peek().is_some()
        && definitions.all(|definition| {
            load(*definition)
                || (matches!(
                    crate::compiled::decoded(*definition),
                    Some(quench_runtime::staged::Operation::Move { .. })
                ) && moved_from_load(instructions, definition.register_b(), load, followed))
        })
}

/// Whether a move's `source` may hold what a load gives: loads alone define it, or the loop
/// defines it not at all, so it holds its entry value (`let p = head; while (p) p = p.next`).
pub(crate) fn moved_from_load(
    instructions: &[WideInstruction],
    source: Register,
    load: fn(WideInstruction) -> bool,
    followed: &mut Vec<Register>,
) -> bool {
    !instructions
        .iter()
        .any(|candidate| candidate.defined_register() == Some(source))
        || loads_define(instructions, source, load, followed)
}

pub(crate) fn field_reads_alone_define(
    instructions: &[WideInstruction],
    register: Register,
) -> bool {
    loads_alone_define(instructions, register, is_field_read)
}

/// A named field read (`GetField`).
pub(crate) fn is_field_read(instruction: WideInstruction) -> bool {
    quench_runtime::staged::reads_named_field(instruction.op())
}

/// An element read (`GetIndex`).
// merge: HEAD also matched `ElementReadOperand`; theirs' staged query covers `GetIndex` only.
pub(crate) fn is_element_read(instruction: WideInstruction) -> bool {
    quench_runtime::staged::reads_element(instruction.op())
}

/// A field read or an element read: the loads whose result a field read may take as its receiver.
pub(crate) fn is_receiver_load(instruction: WideInstruction) -> bool {
    is_field_read(instruction) || is_element_read(instruction)
}
