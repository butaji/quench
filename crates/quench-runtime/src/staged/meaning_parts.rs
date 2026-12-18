//! The parts and kinds of decoded rows a tier reads instead of destructuring `Operation` variants: a
//! row's registers, operators and slots, and the classifications (`HeapRow`, ...) a tier
//! dispatches on.

use super::{NumberOperation, Operation, Protocol};
use crate::bytecode::Register;

/// The destination, `(depth, slot)` and root flag of the decoded `operation`, where it is a capture read.
#[allow(unreachable_patterns)]
pub fn capture_read<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, (u16, u16), bool)> {
    match operation? {
        Operation::LoadCapture {
            destination,
            depth,
            slot,
            root,
        } => Some((*destination, (*depth, *slot), *root)),
        _ => None,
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
    match operation? {
        Operation::Number(NumberOperation::Arithmetic(
            crate::staged::numeric::ArithmeticOperation { operation, .. },
        )) => Some(*operation),
        _ => None,
    }
}

/// The Number bitwise operator a decoded `operation` applies, where it is a Number bitwise row.
#[allow(unreachable_patterns)]
pub fn number_bitwise_operator<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::vm::operations::NumberBitwise> {
    match operation? {
        Operation::Number(NumberOperation::Bitwise(crate::staged::numeric::BitwiseOperation {
            operation,
            mode: crate::staged::numeric::ArithmeticMode::Canonical,
            ..
        })) => Some(*operation),
        _ => None,
    }
}

/// The branch register, the truthiness its `JumpIf` takes, and its truthiness rule.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[allow(unreachable_patterns)]
pub fn jump_if_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, bool, crate::staged::TruthRule)> {
    match operation? {
        Operation::JumpIf {
            register,
            taken,
            truth,
        } => Some((*register, *taken, *truth)),
        _ => None,
    }
}

/// The access a decoded `operation` makes to an array: `Some(true)` for an element read, `Some(false)` for an
/// element write or the object-coercible check before one, `None` for any other operation.
#[allow(unreachable_patterns)]
pub fn element_access_operation<W, P>(operation: Option<&Operation<W, P>>) -> Option<bool> {
    match operation? {
        Operation::ElementRead { .. } => Some(true),
        Operation::ElementWrite { .. } | Operation::RequireObjectCoercible { .. } => Some(false),
        Operation::CountedLoop(_) | operation_variants!() => None,
    }
}

/// The base register of a decoded element read or write, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn element_access_base<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation? {
        Operation::ElementRead { base, .. } | Operation::ElementWrite { base, .. } => Some(*base),
        _ => None,
    }
}

/// The source register a decoded `Throw` throws, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn thrown_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation? {
        Operation::Throw { source } => Some(*source),
        _ => None,
    }
}

/// The array, element index and value of a decoded literal `DefineElement`, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn define_element_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, u32, Register)> {
    match operation? {
        Operation::DefineElement {
            array,
            index,
            value,
        } => Some((*array, *index, *value)),
        _ => None,
    }
}

/// The window and visible register of a decoded counted loop step (`CountedLoopStep`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn counted_step_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(crate::bytecode::LoopWindow, Register)> {
    match operation? {
        Operation::CountedLoop(edge) => match edge.phase {
            super::LoopPhase::Step { register } => Some((edge.window, register)),
            super::LoopPhase::Prep => None,
        },
        _ => None,
    }
}

/// The window of a decoded counted loop preparation (`CountedLoopPrep`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn counted_prep_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::bytecode::LoopWindow> {
    match operation? {
        Operation::CountedLoop(edge) => match edge.phase {
            super::LoopPhase::Prep => Some(edge.window),
            super::LoopPhase::Step { .. } => None,
        },
        _ => None,
    }
}

/// The destination and constant of a decoded `LoadConst`, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn load_const_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, super::Constant)> {
    match operation? {
        Operation::LoadConst {
            destination,
            constant,
        } => Some((*destination, *constant)),
        _ => None,
    }
}

/// The destination, source and truthiness rule of a decoded `LogicalNot`, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn logical_not_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, crate::staged::TruthRule)> {
    match operation? {
        Operation::LogicalNot {
            destination,
            source,
            truth,
        } => Some((*destination, *source, *truth)),
        _ => None,
    }
}

/// The destination, source and direction of a decoded Number increment or decrement into a register.
#[allow(unreachable_patterns)]
pub fn inc_dec_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, bool)> {
    match operation? {
        Operation::Number(NumberOperation::IncDec(crate::staged::numeric::IncDecOperation {
            destination,
            source,
            decrement,
            ..
        })) => Some((*destination, *source, *decrement)),
        _ => None,
    }
}

/// The destination, operand and label range of a decoded int32 case index, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn int_case_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, crate::bytecode::Operand, i32, i32)> {
    match operation? {
        Operation::Number(NumberOperation::IntCase(crate::staged::numeric::IntCaseOperation {
            destination,
            source,
            minimum,
            maximum,
            ..
        })) => Some((*destination, *source, *minimum, *maximum)),
        _ => None,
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
    match operation? {
        Operation::CompareJump {
            comparison,
            left,
            right,
            negate,
        } => (*negate).then_some((*comparison, *left, *right)),
        _ => None,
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
    Some(match operation? {
        Operation::LoadCapture { .. } => HeapRow::Capture,
        Operation::StoreCapture { .. } => HeapRow::CaptureStore,
        Operation::ElementRead { .. } => HeapRow::ElementRead,
        Operation::ElementWrite { .. } => HeapRow::ElementWrite,
        Operation::LoadThis { .. } => HeapRow::This,
        Operation::LoadLocalPlain { .. } => HeapRow::LocalLoad,
        Operation::StoreLocalPlain { result: None, .. } => HeapRow::LocalStore,
        _ => return None,
    })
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
    /// Lua `#x` sequence length (`UNARY_OP_SEQUENCE_LENGTH`).
    SequenceLength,
    /// A `typeof` string or test (`TypeofString`, `TypeofTest`).
    TypeofWord,
}

/// The fast arm the decoded `operation` takes, where its kind names one.
#[allow(unreachable_patterns)]
pub fn fast_arm_kind<W, P>(operation: Option<&Operation<W, P>>) -> Option<FastArm> {
    Some(match operation? {
        Operation::PropertyKey { .. } => FastArm::Key,
        Operation::Protocol {
            step:
                Protocol::AppendArray {
                    length: 0,
                    spread: false,
                },
            operands: [_, Some(_)],
            ..
        } => FastArm::Append,
        Operation::ForInNext { .. } => FastArm::ForIn,
        Operation::TypeofIndex { .. } => FastArm::TypeofIndex,
        Operation::RequireIteratorResult { .. } => FastArm::Object,
        Operation::RequireObjectCoercible { .. } => FastArm::Coercible,
        #[cfg(not(stencil_build))]
        Operation::Unary { operator, .. }
            if *operator == crate::bytecode::UNARY_OP_SEQUENCE_LENGTH =>
        {
            FastArm::SequenceLength
        }
        Operation::Unary { .. } => FastArm::Unary,
        Operation::TypeofString { .. } | Operation::TypeofTest { .. } => FastArm::TypeofWord,
        _ => return None,
    })
}
