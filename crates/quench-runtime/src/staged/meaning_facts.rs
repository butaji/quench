//! Staged queries the facts tier code asks instead of naming opcodes or matching `Operation` variants.
//! The instruction queries read `meaning::means`, the operation queries test a decoded `Operation` the
//! tier already holds, so the semantics own every variant the facts tier looks at.

use super::meaning::{Meaning, means};
use super::{NumberOperation, Operation};
use crate::bytecode::{Register, WideInstruction};

/// Whether `instruction` denotes a comparison jump (`CompareJump`, `JumpBinaryFalse`).
pub fn is_compare_jump(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::CompareJump)
}

/// Whether the decoded `operation` is a comparison jump (`CompareJump`).
pub fn is_compare_jump_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::CompareJump { .. }))
}

/// Whether the decoded `operation` loads a constant (`LoadConst`).
pub fn is_load_const_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::LoadConst { .. }))
}

/// Whether the decoded `operation` copies a register (`Move`).
pub fn is_move_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::Move { .. }))
}

/// The case slot a dense switch's `IntCase` writes, where `operation` is one.
pub fn int_case_destination<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IntCase { destination, .. })) => Some(*destination),
        _ => None,
    }
}

/// Whether the decoded `operation` is a Number increment or decrement (`IncDec`).
pub fn is_number_inc_dec_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Number(NumberOperation::IncDec { .. }))
    )
}

/// Whether the decoded `operation` is a Number conversion to a numeric value (`ToNumeric`).
pub fn is_to_numeric_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Number(NumberOperation::ToNumeric { .. }))
    )
}

/// Whether the decoded `operation` checks a register is not `null` or `undefined` (`RequireObjectCoercible`).
pub fn is_require_object_coercible_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::RequireObjectCoercible { .. }))
}

/// Whether the decoded `operation` reads or writes a named field (`GetField`, `SetField`).
pub fn is_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::GetField { .. } | Operation::SetField { .. })
    )
}

/// Whether the decoded `operation` keeps every object shape it touches: a `this` or capture load, or an
/// element read or write.
pub fn keeps_object_shape_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(
            Operation::LoadThis { .. }
                | Operation::LoadCapture { .. }
                | Operation::ElementRead { .. }
                | Operation::ElementReadOperand { .. }
                | Operation::ElementWrite { .. }
        )
    )
}

/// The register a decoded Number decrement steps in place (`register--`, its destination the source), where
/// `operation` is one.
pub fn decremented_in_place<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IncDec {
            destination,
            source,
            decrement: true,
            ..
        })) if destination == source => Some(*destination),
        _ => None,
    }
}

/// The value register a decoded element store writes, where `operation` is an `ElementWrite`.
pub fn element_write_value<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::ElementWrite { value, .. }) => Some(*value),
        _ => None,
    }
}
