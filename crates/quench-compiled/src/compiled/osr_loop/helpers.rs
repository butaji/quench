//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;
use quench_runtime::bytecode::{ImmediateRole, OperandRef};

/// Visits every constant-pool index named by `instruction`'s immediate or operand fields.
pub(crate) fn for_each_constant_index(instruction: WideInstruction, mut visit: impl FnMut(usize)) {
    if let Some(index) = instruction.immediate_as(ImmediateRole::ConstantIndex) {
        visit(index as usize);
    } else if let Some((_, index)) =
        quench_runtime::staged::Operation::<(), ()>::decode_constant_load(instruction)
    {
        visit(index);
    }
    for &field in InstructionField::ALL {
        if matches!(
            instruction.op().field_layout(field),
            FieldLayout::Operand | FieldLayout::NumericIndexOperand
        ) && let Some(index) = Operand(instruction.field_value(field)).constant_index()
        {
            visit(usize::from(index));
        }
    }
}

/// Sorts and deduplicates `(constant_index, value)` entries into a compact boxed slice.
pub(crate) fn finish_sparse_constants<T>(mut entries: Vec<(u32, T)>) -> Box<[(u32, T)]> {
    entries.sort_unstable_by_key(|&(index, _)| index);
    entries.dedup_by_key(|&mut (index, _)| index);
    entries.into_boxed_slice()
}

/// Collects only constants referenced by `code` that `map` accepts, sorted by pool index.
pub(crate) fn collect_sparse_constants<S, T>(
    code: &[WideInstruction],
    pool: &[S],
    map: impl Fn(&S) -> Option<T>,
) -> Box<[(u32, T)]> {
    let mut entries = Vec::new();
    for &instruction in code {
        for_each_constant_index(instruction, |index| {
            if let (Ok(key), Some(value)) = (u32::try_from(index), pool.get(index).and_then(&map)) {
                entries.push((key, value));
            }
        });
    }
    finish_sparse_constants(entries)
}

/// Binary-searches a sorted sparse constant slice by constant-pool index.
pub(crate) fn lookup_sparse_constant<T: Copy>(entries: &[(u32, T)], index: usize) -> Option<T> {
    let key = u32::try_from(index).ok()?;
    let pos = entries.binary_search_by_key(&key, |&(i, _)| i).ok()?;
    Some(entries[pos].1)
}

/// Whether `instruction` is a comparison branch (`JumpBinaryFalse`), by its staged decode.
pub fn comparison_jump(instruction: WideInstruction) -> bool {
    // merge: kept as a helper because several admission arms test it; it now asks the staged query.
    quench_runtime::staged::compare_jump(instruction.op())
}

/// A nullish comparison branch that can be emitted from the tagged value word. Strict
/// identity compares one constant. Loose equality against null or undefined matches either
/// nullish value; Abstract Equality does not coerce an object when the other operand is null.
pub fn identity_branch(
    instruction: WideInstruction,
    constants: &[Value],
) -> Option<IdentityBranch> {
    if !quench_runtime::staged::compare_jump(instruction.op()) {
        return None;
    }
    quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())?;
    let (register, constant) = match (
        instruction.operand_b().decode()?,
        instruction.operand_c().decode()?,
    ) {
        (OperandRef::Register(register), OperandRef::Constant(index))
        | (OperandRef::Constant(index), OperandRef::Register(register)) => {
            (register, *constants.get(usize::from(index))?)
        }
        _ => return None,
    };
    let nullish_constant = constant.is_null() || constant.is_undefined();
    nullish_constant.then_some(IdentityBranch { register })
}

/// The register and constant index of a strict (in)equality jump of a register and a constant that is
/// no Number (`=== "o"`): the value a string the region compares holds by its identity or its units,
/// which its tagged word carries (`admit`, `tagged_registers_with_failure`).
pub fn strict_constant_test(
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
        instruction.operand_b().decode()?,
        instruction.operand_c().decode()?,
    ) {
        (OperandRef::Register(register), OperandRef::Constant(index))
        | (OperandRef::Constant(index), OperandRef::Register(register)) => (register, index),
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
pub fn loads_alone_define(
    instructions: &[WideInstruction],
    register: Register,
    load: fn(WideInstruction) -> bool,
) -> bool {
    loads_define(instructions, register, load, &mut Vec::new())
}

/// `loads_alone_define`, through the moves not yet `followed`.
pub fn loads_define(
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
                || (quench_runtime::staged::meaning_facts::is_move_operation(
                    crate::compiled::decoded(*definition).as_ref(),
                ) && moved_from_load(instructions, definition.register_b(), load, followed))
        })
}

/// Whether a move's `source` may hold what a load gives: loads alone define it, or the loop
/// defines it not at all, so it holds its entry value (`let p = head; while (p) p = p.next`).
pub fn moved_from_load(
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

pub fn field_reads_alone_define(
    instructions: &[WideInstruction],
    register: Register,
) -> bool {
    loads_alone_define(instructions, register, is_field_read)
}

/// A named field read (`GetField`).
pub fn is_field_read(instruction: WideInstruction) -> bool {
    quench_runtime::staged::reads_named_field(instruction.op())
}

/// An element read (`GetIndex`).
// merge: HEAD also matched `ElementReadOperand`; theirs' staged query covers `GetIndex` only.
pub fn is_element_read(instruction: WideInstruction) -> bool {
    quench_runtime::staged::reads_element(instruction.op())
}

/// A field read or an element read: the loads whose result a field read may take as its receiver.
pub fn is_receiver_load(instruction: WideInstruction) -> bool {
    is_field_read(instruction) || is_element_read(instruction)
}
