//! The parts and kinds of decoded rows a tier reads instead of destructuring `Operation` variants: a
//! row's registers, operators and slots, and the classifications (`ValueStep`, `HeapRow`, ...) a tier
//! dispatches on.

use super::{NumberOperation, Operation, Protocol};
use crate::bytecode::{FieldLookup, Register};
use crate::staged::numeric::ArithmeticOperation;
use crate::vm::operations::NumberArithmetic;

/// The case slot a dense switch's `IntCase` writes, where `operation` is one.
pub fn int_case_destination<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IntCase(
            crate::staged::numeric::IntCaseOperation { destination, .. },
        ))) => Some(*destination),
        _ => None,
    }
}

/// The register a decoded Number decrement steps in place (`register--`, its destination the source), where
/// `operation` is one.
pub fn decremented_in_place<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IncDec(
            crate::staged::numeric::IncDecOperation {
                destination,
                source,
                decrement: true,
                ..
            },
        ))) if destination == source => Some(*destination),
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

/// One step of a straight-line value body as the staged rows read it: the operations a body-shape
/// proof (`vm::wasm_js::copy_shape`) follows, with every other operation as `Other`.
pub enum ValueStep {
    /// `Nop`.
    Nop,
    /// A register copy (`Move`).
    Move {
        destination: Register,
        source: Register,
    },
    /// A frame-local read, plain or checked.
    LoadLocal { destination: Register, slot: u16 },
    /// A non-root capture read.
    LoadCapture {
        destination: Register,
        depth: u16,
        slot: u16,
    },
    /// A field read by atom.
    FieldRead {
        destination: Register,
        atom: crate::bytecode::Atom,
        base: crate::bytecode::FieldBase,
    },
    /// A number addition.
    Add {
        destination: Register,
        left: crate::bytecode::Operand,
        right: crate::bytecode::Operand,
    },
    /// A call site.
    Call(super::Invocation),
    /// A return of `source`.
    Return(Register),
    /// Any other operation.
    Other,
}

/// The `ValueStep` the decoded `operation` is; the semantics own every variant it names.
pub fn value_step(operation: Operation<(), ()>) -> ValueStep {
    match operation {
        Operation::Number(NumberOperation::Arithmetic(ArithmeticOperation {
            destination,
            left,
            right,
            operation: NumberArithmetic::Add,
            ..
        })) => ValueStep::Add {
            destination,
            left,
            right,
        },
        Operation::Call(super::CallOperation::Site(call)) => ValueStep::Call(call),
        Operation::Return { source } => ValueStep::Return(source),
        other => frame_value_step(other),
    }
}

/// The register and frame reads of a value body (`Nop`, `Move`, local and capture loads, field reads); any other
/// operation is `Other`.
fn frame_value_step(operation: Operation<(), ()>) -> ValueStep {
    match operation {
        Operation::Nop => ValueStep::Nop,
        Operation::Move {
            destination,
            source,
        } => ValueStep::Move {
            destination,
            source,
        },
        Operation::LoadLocalPlain { destination, slot }
        | Operation::LoadLocalChecked {
            destination, slot, ..
        } => ValueStep::LoadLocal { destination, slot },
        Operation::LoadCapture {
            destination,
            depth,
            slot,
            root: false,
        } => ValueStep::LoadCapture {
            destination,
            depth,
            slot,
        },
        Operation::GetField {
            lookup: FieldLookup::Atom { atom, base, .. },
            destination,
            ..
        } => ValueStep::FieldRead {
            destination,
            atom,
            base,
        },
        _ => ValueStep::Other,
    }
}

/// The capture slot the decoded `operation` loads from the frame's own scope (`LoadCapture` at depth zero).
pub fn own_capture_slot<W, P>(operation: Option<&Operation<W, P>>) -> Option<u16> {
    match operation {
        Some(Operation::LoadCapture { depth: 0, slot, .. }) => Some(*slot),
        _ => None,
    }
}

/// The register a decoded `Return` returns, where `operation` is one.
pub fn returned_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Return { source }) => Some(*source),
        _ => None,
    }
}

/// The Number arithmetic operator a decoded `operation` applies, where it is a Number arithmetic row.
pub fn number_arithmetic_operator<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::vm::operations::NumberArithmetic> {
    match operation {
        Some(Operation::Number(NumberOperation::Arithmetic(
            crate::staged::numeric::ArithmeticOperation { operation, .. },
        ))) => Some(*operation),
        _ => None,
    }
}

/// The Number bitwise operator a decoded `operation` applies, where it is a Number bitwise row.
pub fn number_bitwise_operator<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::vm::operations::NumberBitwise> {
    match operation {
        Some(Operation::Number(NumberOperation::Bitwise(
            crate::staged::numeric::BitwiseOperation { operation, .. },
        ))) => Some(*operation),
        _ => None,
    }
}

/// The branch register and the truthiness its `JumpIf` takes, where `operation` is a `JumpIf`.
#[inline(always)]
pub fn jump_if_parts<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, bool)> {
    match operation {
        Some(Operation::JumpIf { register, taken }) => Some((*register, *taken)),
        _ => None,
    }
}

/// The access a decoded `operation` makes to an array: `Some(true)` for an element read, `Some(false)` for an
/// element write or the object-coercible check before one, `None` for any other operation.
pub fn element_access_operation<W, P>(operation: Option<&Operation<W, P>>) -> Option<bool> {
    match operation? {
        Operation::ElementRead { .. } => Some(true),
        Operation::ElementWrite { .. } | Operation::RequireObjectCoercible { .. } => Some(false),
        _ => None,
    }
}

/// What a loop kernel's symbolic file makes of a decoded operation: a copy, a capture, a field read, a Number
/// step, an element access, or nothing the file models.
pub enum FileStep {
    /// A register copy of `source`.
    Copy { source: Register },
    /// A capture read.
    Capture,
    /// A named field read.
    Field,
    /// A Number increment or decrement of `source`.
    Increment { source: Register, decrement: bool },
    /// An element read of `base[key]`.
    ElementRead {
        base: Register,
        key: crate::bytecode::Operand,
    },
    /// An element write of `value` to `base[key]`.
    ElementWrite {
        value: Register,
        base: Register,
        key: Register,
    },
    /// Any other operation.
    Other,
}

/// The `FileStep` the decoded `operation` is; the semantics own every variant it names.
pub fn file_step(operation: Option<Operation<(), ()>>) -> FileStep {
    match operation {
        Some(Operation::Move { source, .. }) => FileStep::Copy { source },
        Some(Operation::LoadCapture { .. }) => FileStep::Capture,
        Some(Operation::GetField { .. }) => FileStep::Field,
        Some(Operation::Number(NumberOperation::IncDec(op))) => FileStep::Increment {
            source: op.source,
            decrement: op.decrement,
        },
        Some(Operation::ElementRead { base, key, .. }) => FileStep::ElementRead { base, key },
        Some(Operation::ElementWrite {
            value, base, key, ..
        }) => FileStep::ElementWrite { value, base, key },
        _ => FileStep::Other,
    }
}

/// The base register of a decoded element read or write, where `operation` is one.
pub fn element_access_base<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::ElementRead { base, .. } | Operation::ElementWrite { base, .. }) => {
            Some(*base)
        }
        _ => None,
    }
}

/// The source register a decoded `Throw` throws, where `operation` is one.
pub fn thrown_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Throw { source }) => Some(*source),
        _ => None,
    }
}

/// The array, element index and value of a decoded literal `DefineElement`, where `operation` is one.
pub fn define_element_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, u32, Register)> {
    match operation {
        Some(Operation::DefineElement {
            array,
            index,
            value,
        }) => Some((*array, *index, *value)),
        _ => None,
    }
}

/// The destination and constant of a decoded `LoadConst`, where `operation` is one.
pub fn load_const_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, super::Constant)> {
    match operation {
        Some(Operation::LoadConst {
            destination,
            constant,
        }) => Some((*destination, *constant)),
        _ => None,
    }
}

/// The destination and source of a decoded `LogicalNot`, where `operation` is one.
pub fn logical_not_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register)> {
    match operation {
        Some(Operation::LogicalNot {
            destination,
            source,
        }) => Some((*destination, *source)),
        _ => None,
    }
}

/// The destination, source and direction of a decoded Number increment or decrement into a register.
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
        _ => None,
    }
}

/// The destination, operand and label range of a decoded int32 case index, where `operation` is one.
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
        _ => None,
    }
}

/// The comparison and operands of a decoded negated `CompareJump` (`JumpBinaryFalse`), where `operation` is one.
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
pub fn heap_row_kind<W, P>(operation: Option<&Operation<W, P>>) -> Option<HeapRow> {
    match operation {
        Some(Operation::LoadCapture { .. }) => Some(HeapRow::Capture),
        Some(Operation::StoreCapture { .. }) => Some(HeapRow::CaptureStore),
        Some(Operation::ElementRead { .. }) => Some(HeapRow::ElementRead),
        Some(Operation::ElementWrite { .. }) => Some(HeapRow::ElementWrite),
        Some(Operation::LoadThis { .. }) => Some(HeapRow::This),
        Some(Operation::LoadLocalPlain { .. }) => Some(HeapRow::LocalLoad),
        Some(Operation::StoreLocalPlain { result: None, .. }) => Some(HeapRow::LocalStore),
        _ => None,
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
        _ => None,
    }
}
