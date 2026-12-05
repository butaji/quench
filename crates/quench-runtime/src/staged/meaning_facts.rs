//! Staged queries the facts tier code asks instead of naming opcodes or matching `Operation` variants.
//! The instruction queries read `meaning::means`, the operation queries test a decoded `Operation` the
//! tier already holds, so the semantics own every variant the facts tier looks at.

use super::meaning::{Meaning, means};
use super::protocol_classes::ClassStep;
use super::{NumberOperation, Operation, Passing, Protocol, Suspension};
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

/// Whether the decoded `operation` is an unconditional jump (`Jump`).
pub fn is_jump_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::Jump))
}

/// Whether the decoded `operation` stores a named field (`SetField`).
pub fn is_set_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::SetField { .. }))
}

/// Whether the decoded `operation` stores a named field into a register receiver, not `this`.
pub fn is_register_set_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::SetField { base: Some(_), .. }))
}

/// Whether the decoded `operation` stores an element (`ElementWrite`).
pub fn is_element_write_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::ElementWrite { .. }))
}

/// Whether the decoded `operation` loads a capture (`LoadCapture`).
pub fn is_load_capture_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::LoadCapture { .. }))
}

/// Whether the decoded `operation` stores a capture (`StoreCapture`).
pub fn is_store_capture_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::StoreCapture { .. }))
}

/// Whether the decoded `operation` is a call spreading a rest parameter (`SpreadCall` with `Passing::Rest`).
pub fn is_rest_spread_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::SpreadCall {
            passing: Passing::Rest,
            ..
        })
    )
}

/// Whether the decoded `operation` names a function (`SetFunctionName`, a class protocol step).
pub fn is_set_function_name_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Protocol {
            step: Protocol::Class(ClassStep::SetFunctionName { .. }),
            ..
        })
    )
}

/// Whether the decoded `operation` defines a named class field (`DefineField`).
pub fn is_define_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Protocol {
            step: Protocol::Class(ClassStep::DefineField { .. }),
            ..
        })
    )
}

/// Whether the decoded `operation` reads a named field (`GetField`).
pub fn is_get_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::GetField { .. }))
}

/// Whether the decoded `operation` is a local increment or decrement (`IncDecLocal`).
pub fn is_inc_dec_local_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::IncDecLocal { .. }))
}

/// Whether the decoded `operation` branches: an unconditional jump, a truthiness jump or a comparison jump.
pub fn is_branch_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Jump | Operation::JumpIf { .. } | Operation::CompareJump { .. })
    )
}

/// One step of a straight-line value body as the staged rows read it: the operations a body-shape
/// proof (`vm::wasm_js::copy_shape`) follows, with every other operation as `Other`.
pub enum ValueStep {
    /// `Nop`.
    Nop,
    /// A register copy (`Move`).
    Move { destination: Register, source: Register },
    /// A frame-local read, plain or checked.
    LoadLocal { destination: Register, slot: u16 },
    /// A non-root capture read.
    LoadCapture { destination: Register, depth: u16, slot: u16 },
    /// A field read by atom.
    FieldRead { destination: Register, atom: crate::bytecode::Atom, base: crate::bytecode::FieldBase },
    /// A number addition.
    Add { destination: Register, left: crate::bytecode::Operand, right: crate::bytecode::Operand },
    /// A call site.
    Call(super::Invocation),
    /// A return of `source`.
    Return(Register),
    /// Any other operation.
    Other,
}

/// The `ValueStep` the decoded `operation` is; the semantics own every variant it names.
pub fn value_step(operation: Operation<(), ()>) -> ValueStep {
    use crate::bytecode::FieldLookup;
    use crate::vm::operations::NumberArithmetic;
    match operation {
        Operation::Nop => ValueStep::Nop,
        Operation::Move { destination, source } => ValueStep::Move { destination, source },
        Operation::LoadLocalPlain { destination, slot }
        | Operation::LoadLocalChecked { destination, slot, .. } => ValueStep::LoadLocal { destination, slot },
        Operation::LoadCapture { destination, depth, slot, root: false } => {
            ValueStep::LoadCapture { destination, depth, slot }
        }
        Operation::GetField { lookup: FieldLookup::Atom { atom, base, .. }, destination, .. } => {
            ValueStep::FieldRead { destination, atom, base }
        }
        Operation::Number(NumberOperation::Arithmetic {
            destination,
            left,
            right,
            operation: NumberArithmetic::Add,
            ..
        }) => ValueStep::Add { destination, left, right },
        Operation::Call(super::CallOperation::Site(call)) => ValueStep::Call(call),
        Operation::Return { source } => ValueStep::Return(source),
        _ => ValueStep::Other,
    }
}

/// Whether the decoded `operation` is a `super(...)` call (`SuperCall`).
pub fn is_super_call_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::SuperCall { .. }))
}

/// Whether the decoded `operation` is a closure literal (`Protocol::Literal` of `LiteralStep::Closure`).
pub fn is_closure_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Protocol {
            step: Protocol::Literal(super::protocol_literals::LiteralStep::Closure { .. }),
            ..
        })
    )
}

/// Whether the decoded `operation` defines a property record of a literal (`LiteralStep::DefinePropertyRecord`).
pub fn is_define_property_record_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Protocol {
            step: Protocol::Literal(super::protocol_literals::LiteralStep::DefinePropertyRecord { .. }),
            ..
        })
    )
}

/// Whether the decoded `operation` throws its first operand (`Throw`).
pub fn is_throw_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::Throw { .. }))
}

/// Whether the decoded `operation` returns (`Return`).
pub fn is_return_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    returned_register(operation).is_some()
}

/// The capture slot the decoded `operation` loads from the frame's own scope (`LoadCapture` at depth zero).
pub fn own_capture_slot<W, P>(operation: Option<&Operation<W, P>>) -> Option<u16> {
    match operation {
        Some(Operation::LoadCapture { depth: 0, slot, .. }) => Some(*slot),
        _ => None,
    }
}

/// The global name access `instruction` makes: `Some(true)` for a store of a global name (`GlobalWrite` that does not
/// initialize), `Some(false)` for a read of one for `typeof` (`GlobalTypeof`), `None` for any other record. A strict
/// code's reference stores where it defines no register.
#[cfg(not(stencil_build))]
pub fn global_name_store(instruction: WideInstruction) -> Option<bool> {
    if super::protocol_values::strict_reference_step(instruction) {
        return Some(instruction.written_registers().next().is_none());
    }
    match super::names::decode::<(), ()>(instruction)? {
        Operation::GlobalWrite {
            initialize: false, ..
        } => Some(true),
        Operation::GlobalTypeof { .. } => Some(false),
        _ => None,
    }
}

/// Whether `instruction` is a by-name read (`LoadName`, or a call's `LoadNameCall`) of a global name.
#[cfg(not(stencil_build))]
pub fn is_load_name(instruction: WideInstruction) -> bool {
    Operation::<(), ()>::decode_load_name(instruction, ()).is_some()
}

/// Whether `instruction` is a by-name read (`LoadName`) that takes no receiver.
#[cfg(not(stencil_build))]
pub fn is_receiverless_load_name(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<(), ()>::decode_load_name(instruction, ()),
        Some(Operation::LoadName { receiver: None, .. })
    )
}

/// Whether `instruction` is a name read that throws where the name is unbound (`Meaning::ThrowingNameLoad`).
pub fn is_throwing_name_load(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::ThrowingNameLoad)
}

/// The constant range `start..start + count` a string-case selector reads (`StringCaseIndex`: `imm` the start, `b`
/// the count), where `instruction` is one.
pub fn string_case_constants(instruction: WideInstruction) -> Option<std::ops::Range<usize>> {
    if !means(instruction, Meaning::StringCaseIndex) {
        return None;
    }
    let start = instruction.imm() as usize;
    start
        .checked_add(usize::from(instruction.b()))
        .map(|end| start..end)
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
        Some(Operation::Number(NumberOperation::Arithmetic { operation, .. })) => Some(*operation),
        _ => None,
    }
}

/// The Number bitwise operator a decoded `operation` applies, where it is a Number bitwise row.
pub fn number_bitwise_operator<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::vm::operations::NumberBitwise> {
    match operation {
        Some(Operation::Number(NumberOperation::Bitwise { operation, .. })) => Some(*operation),
        _ => None,
    }
}

/// Whether the decoded `operation` is a checked local row, admitted only on a frame whose slots are its own
/// plain locals (`LoadLocalChecked`, `StoreLocalChecked`, `InitializeLocal`).
#[inline(always)]
pub fn needs_plain_locals<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(
            Operation::LoadLocalChecked { .. }
                | Operation::StoreLocalChecked { .. }
                | Operation::InitializeLocal { .. }
        )
    )
}

/// Whether the decoded `operation` is a register-frame row: a move, a plain local access or a jump
/// (`Move`, `LoadLocalPlain`, `StoreLocalPlain`, `Jump`, `JumpIf`).
#[inline(always)]
pub fn is_register_row_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(
            Operation::Move { .. }
                | Operation::LoadLocalPlain { .. }
                | Operation::StoreLocalPlain { .. }
                | Operation::Jump
                | Operation::JumpIf { .. }
        )
    )
}

/// The branch register and the truthiness its `JumpIf` takes, where `operation` is a `JumpIf`.
#[inline(always)]
pub fn jump_if_parts<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, bool)> {
    match operation {
        Some(Operation::JumpIf { register, taken }) => Some((*register, *taken)),
        _ => None,
    }
}

/// Whether `instruction` is a Number constant load (`LoadConst`), by its meaning.
pub fn is_load_const_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::LoadConst)
}

/// Whether `instruction` is a register copy (`Move`), by its meaning.
pub fn is_move_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Move)
}

/// Whether `instruction` is a Number increment or decrement (`IncDec`), by its meaning.
pub fn is_inc_dec_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::IncDec)
}

/// Whether `instruction` is a binary operator (`Binary`), by its meaning.
pub fn is_binary_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Binary)
}

/// Whether the decoded `operation` reads or writes a capture (`LoadCapture`, `StoreCapture`).
pub fn is_capture_access_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::LoadCapture { .. } | Operation::StoreCapture { .. })
    )
}

/// Whether the decoded `operation` stores a binding: a capture store, or a global write that does not initialize.
pub fn is_binding_store_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::StoreCapture { .. } | Operation::GlobalWrite { initialize: false, .. })
    )
}

/// Whether the decoded `operation` is a named field store a loop region admits: every `SetField` but a strict
/// one to `this`.
pub fn is_admitted_store_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::SetField { base, strict, .. }) if !(*strict && base.is_none())
    )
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
    ElementRead { base: Register, key: crate::bytecode::Operand },
    /// An element write of `value` to `base[key]`.
    ElementWrite { value: Register, base: Register, key: Register },
    /// Any other operation.
    Other,
}

/// The `FileStep` the decoded `operation` is; the semantics own every variant it names.
pub fn file_step(operation: Option<Operation<(), ()>>) -> FileStep {
    match operation {
        Some(Operation::Move { source, .. }) => FileStep::Copy { source },
        Some(Operation::LoadCapture { .. }) => FileStep::Capture,
        Some(Operation::GetField { .. }) => FileStep::Field,
        Some(Operation::Number(NumberOperation::IncDec { source, decrement, .. })) => {
            FileStep::Increment { source, decrement }
        }
        Some(Operation::ElementRead { base, key, .. }) => FileStep::ElementRead { base, key },
        Some(Operation::ElementWrite { value, base, key, .. }) => {
            FileStep::ElementWrite { value, base, key }
        }
        _ => FileStep::Other,
    }
}

/// The raw `Binary` meaning of `instruction`, before any decode (`is_binary` decodes first).
pub fn denotes_binary(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Binary)
}

/// The raw `Unary` meaning of `instruction`.
pub fn denotes_unary(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Unary)
}

/// The raw `NumericArithmetic` meaning of `instruction`.
pub fn denotes_numeric_arithmetic(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::NumericArithmetic)
}

/// The raw `SetFunctionName` meaning of `instruction`.
pub fn denotes_set_function_name(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::SetFunctionName)
}

/// The raw `LoadConst` meaning of `instruction`.
pub fn denotes_load_const(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::LoadConst)
}

/// The raw `BranchTable` meaning of `instruction`: a dense int switch, planned as a compare tree.
pub fn denotes_branch_table(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::BranchTable)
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

/// Whether the decoded `operation` reads an element of a register base (`ElementRead`).
pub fn is_element_read_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::ElementRead { .. }))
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
        Some(Operation::Number(NumberOperation::IncDec {
            destination,
            source,
            decrement,
            ..
        })) => Some((*destination, *source, *decrement)),
        _ => None,
    }
}

/// The destination, operand and label range of a decoded int32 case index, where `operation` is one.
pub fn int_case_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, crate::bytecode::Operand, i32, i32)> {
    match operation {
        Some(Operation::Number(NumberOperation::IntCase {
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

/// Whether the decoded `operation` reads a global name's `typeof` (`GlobalTypeof`).
pub fn is_global_typeof_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::GlobalTypeof { .. }))
}

/// Whether the decoded `operation` is a by-name read of a call's receiver (`LoadName` with a receiver).
pub fn is_receiver_load_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::LoadName {
            receiver: Some(_),
            ..
        })
    )
}

/// Whether the decoded `operation` is a by-name read with no receiver (`LoadName`).
pub fn is_bare_load_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::LoadName { receiver: None, .. }))
}

/// Whether the decoded `operation` does nothing (`Nop`).
pub fn is_nop_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::Nop))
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

/// The iterator register and the destination register of a decoded `yield*` (`YieldStar`) row, where
/// `instruction` is one: the register the delegate is held in, and the one the resumed value goes to.
pub fn delegated_iterator_registers(instruction: WideInstruction) -> Option<(Register, Register)> {
    match Operation::<u64, ()>::of(instruction)? {
        Operation::Suspend {
            kind: Suspension::YieldStar { iterator, .. },
            destination,
            ..
        } => Some((iterator, destination)),
        _ => None,
    }
}

/// Whether `instruction` reads or writes a frame local that capture layout may move into the
/// environment: a checked local load or store (`LoadLocal`, `StoreLocal`).
pub fn is_relocatable_local_access(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<u64, ()>::of(instruction),
        Some(Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. })
    )
}
