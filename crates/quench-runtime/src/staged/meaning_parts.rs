//! The parts and kinds of decoded rows a tier reads instead of destructuring `Operation` variants: a
//! row's registers, operators and slots, and the classifications (`HeapRow`, ...) a tier
//! dispatches on.

use super::meaning::operation_variants;
use super::{NumberOperation, Operation, Protocol};
use crate::bytecode::Register;

/// The destination, `(depth, slot)` and root flag of the decoded `operation`, where it is a capture read.
#[allow(unreachable_patterns)]
pub fn capture_read<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, (u16, u16), bool)> {
    match operation {
        Some(Operation::LoadCapture {
            destination,
            depth,
            slot,
            root,
        }) => Some((*destination, (*depth, *slot), *root)),
        None | Some(operation_variants!()) => None,
    }
}

/// The capture slot the decoded `operation` loads from the frame's own scope (a capture read at depth zero).
pub fn own_capture_slot<W, P>(operation: Option<&Operation<W, P>>) -> Option<u16> {
    capture_read(operation).and_then(|(_, (depth, slot), _)| (depth == 0).then_some(slot))
}

/// The Number arithmetic operator a decoded `operation` applies, where it is a Number arithmetic row.
#[allow(unreachable_patterns)]
pub fn number_arithmetic_operator<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::vm::operations::NumberArithmetic> {
    match operation {
        Some(Operation::Number(NumberOperation::Arithmetic(
            crate::staged::numeric::ArithmeticOperation { operation, .. },
        ))) => Some(*operation),
        None | Some(operation_variants!()) => None,
    }
}

/// The Number bitwise operator a decoded `operation` applies, where it is a Number bitwise row.
#[allow(unreachable_patterns)]
pub fn number_bitwise_operator<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::vm::operations::NumberBitwise> {
    match operation {
        Some(Operation::Number(NumberOperation::Bitwise(
            crate::staged::numeric::BitwiseOperation {
                operation,
                mode: crate::staged::numeric::ArithmeticMode::Canonical,
                ..
            },
        ))) => Some(*operation),
        None | Some(operation_variants!()) => None,
    }
}

/// The branch register, the truthiness its `JumpIf` takes, and its truthiness rule.
#[inline(always)]
#[allow(unreachable_patterns)]
pub fn jump_if_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, bool, crate::staged::TruthRule)> {
    match operation {
        Some(Operation::JumpIf {
            register,
            taken,
            truth,
        }) => Some((*register, *taken, *truth)),
        None | Some(operation_variants!()) => None,
    }
}

/// The access a decoded `operation` makes to an array: `Some(true)` for an element read, `Some(false)` for an
/// element write or the object-coercible check before one, `None` for any other operation.
#[allow(unreachable_patterns)]
pub fn element_access_operation<W, P>(operation: Option<&Operation<W, P>>) -> Option<bool> {
    match operation? {
        Operation::ElementRead { .. } => Some(true),
        Operation::ElementWrite { .. } | Operation::RequireObjectCoercible { .. } => Some(false),
        operation_variants!() => None,
    }
}

/// The base register of a decoded element read or write, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn element_access_base<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::ElementRead { base, .. } | Operation::ElementWrite { base, .. }) => {
            Some(*base)
        }
        None | Some(operation_variants!()) => None,
    }
}

/// The source register a decoded `Throw` throws, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn thrown_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Throw { source }) => Some(*source),
        None | Some(operation_variants!()) => None,
    }
}

/// The array, element index and value of a decoded literal `DefineElement`, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn define_element_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, u32, Register)> {
    match operation {
        Some(Operation::DefineElement {
            array,
            index,
            value,
        }) => Some((*array, *index, *value)),
        None | Some(operation_variants!()) => None,
    }
}

/// The destination and constant of a decoded `LoadConst`, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn load_const_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, super::Constant)> {
    match operation {
        Some(Operation::LoadConst {
            destination,
            constant,
        }) => Some((*destination, *constant)),
        None | Some(operation_variants!()) => None,
    }
}

/// The destination, source and truthiness rule of a decoded `LogicalNot`, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn logical_not_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, crate::staged::TruthRule)> {
    match operation {
        Some(Operation::LogicalNot {
            destination,
            source,
            truth,
        }) => Some((*destination, *source, *truth)),
        None | Some(operation_variants!()) => None,
    }
}

/// The destination, source and direction of a decoded Number increment or decrement into a register.
#[allow(unreachable_patterns)]
pub fn inc_dec_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, bool)> {
    match operation {
        Some(Operation::Number(NumberOperation::IncDec(
            crate::staged::numeric::IncDecOperation {
                destination,
                source,
                decrement,
                ..
            },
        ))) => Some((*destination, *source, *decrement)),
        None | Some(operation_variants!()) => None,
    }
}

/// The destination, operand and label range of a decoded int32 case index, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn int_case_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, crate::bytecode::Operand, i32, i32)> {
    match operation {
        Some(Operation::Number(NumberOperation::IntCase(
            crate::staged::numeric::IntCaseOperation {
                destination,
                source,
                minimum,
                maximum,
                ..
            },
        ))) => Some((*destination, *source, *minimum, *maximum)),
        None | Some(operation_variants!()) => None,
    }
}

/// The comparison and operands of a decoded negated `CompareJump` (`JumpBinaryFalse`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn negated_comparison_jump<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(
    super::compare::Comparison,
    crate::bytecode::Operand,
    crate::bytecode::Operand,
)> {
    match operation {
        Some(Operation::CompareJump {
            comparison,
            left,
            right,
            negate: true,
        }) => Some((*comparison, *left, *right)),
        None | Some(operation_variants!()) => None,
    }
}

/// The checked access a decoded frame-environment local row makes: a read, unless `numeric_write` (a numeric
/// local's own write), and a store's write; any other row's `checked_local`.
pub fn environment_local_access(
    operation: Operation<(), ()>,
    numeric_write: bool,
) -> Option<super::CheckedLocal> {
    match operation {
        Operation::LoadEnvLocal { .. } if !numeric_write => Some(super::CheckedLocal::Read),
        Operation::StoreEnvLocal { initialize, .. } => Some(super::CheckedLocal::Write {
            initializing: initialize,
        }),
        operation => operation.checked_local(),
    }
}

/// The heap row a decoded operation takes, where the base region builds it from its own helper.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HeapRow {
    /// A capture read (`LoadCapture`).
    Capture,
    /// A capture store (`StoreCapture`).
    CaptureStore,
    /// A dense element read (`ElementRead`).
    ElementRead,
    /// A dense element store (`ElementWrite`).
    ElementWrite,
    /// The activation's `this` (`LoadThis`).
    This,
    /// A plain local load (`LoadLocalPlain`).
    LocalLoad,
    /// A plain local store that defines no register (`StoreLocalPlain`).
    LocalStore,
}

/// The heap row kind the decoded `operation` takes, where it is one.
#[allow(unreachable_patterns)]
pub fn heap_row_kind<W, P>(operation: Option<&Operation<W, P>>) -> Option<HeapRow> {
    match operation {
        Some(Operation::LoadCapture { .. }) => Some(HeapRow::Capture),
        Some(Operation::StoreCapture { .. }) => Some(HeapRow::CaptureStore),
        Some(Operation::ElementRead { .. }) => Some(HeapRow::ElementRead),
        Some(Operation::ElementWrite { .. }) => Some(HeapRow::ElementWrite),
        Some(Operation::LoadThis { .. }) => Some(HeapRow::This),
        Some(Operation::LoadLocalPlain { .. }) => Some(HeapRow::LocalLoad),
        Some(Operation::StoreLocalPlain { result: None, .. }) => Some(HeapRow::LocalStore),
        None | Some(operation_variants!()) => None,
    }
}

/// The fast heap arm a decoded operation takes, where its kind names one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FastArm {
    /// A property key (`PropertyKey`).
    Key,
    /// One element appended to a literal array (`AppendArray` of one element).
    Append,
    /// A `for-in` step (`ForInNext`).
    ForIn,
    /// A `typeof` of a name index (`TypeofIndex`).
    TypeofIndex,
    /// An iterator result check (`RequireIteratorResult`).
    Object,
    /// A coercibility check (`RequireObjectCoercible`).
    Coercible,
    /// A unary operation (`Unary`).
    Unary,
    /// A `typeof` string or test (`TypeofString`, `TypeofTest`).
    TypeofWord,
}

/// The fast arm the decoded `operation` takes, where its kind names one.
#[allow(unreachable_patterns)]
pub fn fast_arm_kind<W, P>(operation: Option<&Operation<W, P>>) -> Option<FastArm> {
    match operation {
        Some(Operation::PropertyKey { .. }) => Some(FastArm::Key),
        Some(Operation::Protocol {
            step:
                Protocol::AppendArray {
                    length: 0,
                    spread: false,
                },
            operands: [_, Some(_)],
            ..
        }) => Some(FastArm::Append),
        Some(Operation::ForInNext { .. }) => Some(FastArm::ForIn),
        Some(Operation::TypeofIndex { .. }) => Some(FastArm::TypeofIndex),
        Some(Operation::RequireIteratorResult { .. }) => Some(FastArm::Object),
        Some(Operation::RequireObjectCoercible { .. }) => Some(FastArm::Coercible),
        Some(Operation::Unary { .. }) => Some(FastArm::Unary),
        Some(Operation::TypeofString { .. } | Operation::TypeofTest { .. }) => {
            Some(FastArm::TypeofWord)
        }
        None | Some(operation_variants!()) => None,
    }
}
