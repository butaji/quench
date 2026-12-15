//! The type lattice the facts analysis joins over: joining rows of register types, relations between registers, and the operand and operator queries the transfer function asks.

use super::*;
use quench_runtime::typed_ir::Lattice;
use quench_runtime::bytecode::OperandRef;

/// Joins the `incoming` types into the `known` row, widening a range that grows where `widening`;
/// whether the row changed. Most edges bring a row equal to the one held, register by register:
/// the join of equal types is the type, so only differing registers join.
pub(super) fn join_types(known: &mut [Type], incoming: &[Type], widening: bool) -> bool {
    let mut changed = false;
    for (known, incoming) in known.iter_mut().zip(incoming) {
        if *known == *incoming {
            continue;
        }
        let joined = if widening {
            known.widen(*incoming)
        } else {
            known.join(*incoming)
        };
        changed |= joined != *known;
        *known = joined;
    }
    changed
}

/// Meets the relation rows `known` with `theirs`, those of an incoming state, where both hold
/// rows: a relation the incoming state does not keep is lost; whether one was.
pub(super) fn meet_relations(
    known: [&mut Vec<Option<Register>>; 5],
    theirs: [&[Option<Register>]; 5],
) -> bool {
    let mut changed = false;
    for (rows, theirs) in known.into_iter().zip(theirs) {
        let Some(known) = rows.get_mut(..theirs.len()) else {
            continue;
        };
        if known == theirs {
            continue;
        }
        for (known, theirs) in known.iter_mut().zip(theirs) {
            changed |= lengths::meet(known, *theirs);
        }
    }
    changed
}

/// Narrows the row `types` of the block led by `pc` to the contracts held there; whether one did.
pub(super) fn hold_contracts(contracts: &[Contract], pc: usize, types: &mut [Type]) -> bool {
    let mut changed = false;
    for &(_, register, required) in contracts.iter().filter(|(at, _, _)| *at == pc) {
        let known = &mut types[usize::from(register)];
        if !known.is_subtype(required) {
            *known = required;
            changed = true;
        }
    }
    changed
}

/// Where control goes after an instruction under the lowering this models.
pub(super) enum Flow {
    /// The next instruction.
    Next,
    /// The explicit jump target; conditional fallthrough is handled separately.
    To(usize),
    /// Leaves the function's native code.
    Leaves,
    /// Each entry of a branch table (`bytecode::branch_table_entries`).
    Table,
}

pub(super) fn register(operand: Operand) -> Option<Register> {
    (operand.kind()? == OperandKind::Register)
        .then(|| operand.register_index())
        .flatten()
}

/// The semantic type of an operand, independent of its selected machine view.
pub fn operand_type(
    constants: &[Constant],
    operand: Operand,
    register_type: impl Fn(Register) -> Type,
) -> Type {
    match operand.decode() {
        Some(OperandRef::Register(register)) => register_type(register),
        Some(OperandRef::Constant(index)) => constants
            .get(usize::from(index))
            .map_or(Type::ANY, constant_type),
        _ => Type::ANY,
    }
}

/// Whether a value of type `ty` is known to be no Number (a string, a boolean, `null`): a relation
/// reading it is no Number comparison.
pub fn numberless(ty: Type) -> bool {
    !ty.is_subtype(Type::NUMBER) && !Type::NUMBER.is_subtype(ty)
}

pub fn prove_number(types: &mut [Type], operands: [Operand; 2]) {
    for register in operands.into_iter().filter_map(register) {
        if !types
            .get(usize::from(register))
            .is_some_and(|ty| ty.is_subtype(Type::NUMBER))
        {
            set(types, register, Type::NUMBER);
        }
    }
}

#[quench_macros::test_visible]
pub(super) fn set(types: &mut [Type], register: Register, ty: Type) {
    if let Some(slot) = types.get_mut(usize::from(register)) {
        *slot = ty;
    }
}

/// Whether a binary `operator` yields a Boolean however it completes: an equality, a
/// relation, `instanceof` or `in`.
pub fn boolean_binary(operator: u32) -> bool {
    use oxc_ast::ast::BinaryOperator;
    quench_runtime::vm::operations::equality_operator(operator).is_some()
        || quench_runtime::vm::operations::NumberRelation::from_operator(operator).is_some()
        || [BinaryOperator::Instanceof, BinaryOperator::In]
            .iter()
            .any(|relation| *relation as u32 == operator)
}
