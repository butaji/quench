//! The operands of comparison, Number arithmetic and increment rows, and the binary operator record.

use crate::bytecode::{Operand, Register, WideInstruction};
use crate::staged::meaning::{Meaning, means, operation_variants, performed};
use crate::staged::numeric::{
    ArithmeticMode, ArithmeticOperation, BitwiseOperation, IncDecOperation, IntCaseOperation,
    RemainderOperation, ToNumericOperation,
};
use crate::staged::{Comparison, NumberOperation, Operation};
use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

/// The comparison and operands a decoded comparison jump (`CompareJump`) makes, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn compared_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Comparison, Operand, Operand)> {
    match operation {
        Some(Operation::CompareJump {
            comparison,
            left,
            right,
            ..
        }) => Some((*comparison, *left, *right)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The Number relation a comparison jump's operator names (`==` included) and its operands, where `instruction` is one.
pub fn compared_relation_operands(
    instruction: WideInstruction,
) -> Option<(NumberRelation, Operand, Operand)> {
    let (_, left, right) = compared_operands(performed(instruction).as_ref())?;
    let relation = NumberRelation::from_operator(instruction.binary_operator_field())?;
    Some((relation, left, right))
}

/// The case slot a dense switch's `IntCase` writes, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn int_case_destination<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IntCase(IntCaseOperation {
            destination, ..
        }))) => Some(*destination),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register a Number conversion to a numeric value reads (`ToNumeric`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn to_numeric_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::ToNumeric(ToNumericOperation {
            source, ..
        }))) => Some(*source),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The operator, destination and operands of a decoded Number arithmetic row, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn numeric_arithmetic_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(NumberArithmetic, Register, Operand, Operand)> {
    match operation {
        Some(Operation::Number(NumberOperation::Arithmetic(ArithmeticOperation {
            operation,
            destination,
            left,
            right,
            ..
        }))) => Some((*operation, *destination, *left, *right)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The operator, destination and operands of a decoded Number bitwise row, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn numeric_bitwise_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(NumberBitwise, Register, Operand, Operand)> {
    match operation {
        Some(Operation::Number(NumberOperation::Bitwise(BitwiseOperation {
            operation,
            destination,
            left,
            right,
            mode: ArithmeticMode::Canonical,
        }))) => Some((*operation, *destination, *left, *right)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The left and right operands of a decoded canonical remainder (`%`, not its floor form), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn canonical_remainder_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Operand, Operand)> {
    match operation {
        Some(Operation::Number(NumberOperation::Remainder(RemainderOperation {
            left,
            right,
            mode: ArithmeticMode::Canonical,
            ..
        }))) => Some((*left, *right)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register a decoded Number decrement steps in place (`register--`, its destination the source), where
/// `operation` is one.
#[allow(unreachable_patterns)]
pub fn decremented_in_place<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IncDec(IncDecOperation {
            destination,
            source,
            decrement: true,
            ..
        }))) if destination == source => Some(*destination),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register a decoded Number increment steps in place (`register++`, its destination the source), where
/// `operation` is one.
#[allow(unreachable_patterns)]
pub fn incremented_in_place<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IncDec(IncDecOperation {
            destination,
            source,
            decrement: false,
            ..
        }))) if destination == source => Some(*destination),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register a decoded increment or decrement reads (`IncDec`, into a register or a numeric
/// local), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn inc_dec_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(
            Operation::Number(NumberOperation::IncDec(IncDecOperation { source, .. }))
            | Operation::IncDecLocal { source, .. },
        ) => Some(*source),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The operator and the two operand registers of a binary operator record (`Binary`), where `instruction` is one.
pub fn binary_operator_operands(instruction: WideInstruction) -> Option<(u32, Operand, Operand)> {
    means(instruction, Meaning::Binary).then(|| {
        (
            instruction.binary_operator(),
            instruction.operand_b(),
            instruction.operand_c(),
        )
    })
}
