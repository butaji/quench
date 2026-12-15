//! Staged queries the facts tier code asks instead of naming opcodes or matching `Operation` variants.
//! The instruction queries read `meaning::means`, the operation queries test a decoded `Operation` the
//! tier already holds, so the semantics own every variant the facts tier looks at.

use super::meaning::{Meaning, means};
pub use super::meaning_instructions::*;
pub use super::meaning_parts::*;
use super::protocol_classes::ClassStep;
use super::{NumberOperation, Operation, Passing, Protocol};
use crate::bytecode::{Register, WideInstruction};

mod operands;
mod value_body;
pub use operands::*;
pub use value_body::{ValueStep, value_step};

/// Whether `instruction` denotes a comparison jump (`CompareJump`, `JumpBinaryFalse`).
pub(crate) fn is_compare_jump(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::CompareJump)
}

/// Whether the decoded `operation` is a comparison jump (`CompareJump`).
pub fn is_compare_jump_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::CompareJump { .. }))
}

/// Whether the decoded `operation` loads a constant (`LoadConst`).
pub fn is_load_const_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::LoadConst { .. }))
}

/// Whether the decoded `operation` copies a register (`Move`).
pub fn is_move_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::Move { .. }))
}

/// Whether the decoded `operation` is a Number increment or decrement (`IncDec`).
pub fn is_number_inc_dec_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::Number(NumberOperation::IncDec(_))))
}

/// Whether the decoded `operation` is a Number conversion to a numeric value (`ToNumeric`).
pub fn is_to_numeric_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::Number(NumberOperation::ToNumeric(_))))
}

/// Whether the decoded `operation` throws its operand (`Throw`).
pub fn is_throw_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::Throw { .. }))
}

/// Whether the decoded `operation` suspends its activation on an `await`.
pub fn is_await_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| {
        matches!(op, Operation::Suspend { kind: super::Suspension::Await, .. })
    })
}

/// Whether the decoded `operation` drops a loop's iterator cleanup entry (`IteratorCleanupPop`).
pub fn is_iterator_cleanup_pop_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::IteratorCleanupPop))
}

/// Whether the decoded `operation` checks a register is not `null` or `undefined` (`RequireObjectCoercible`).
pub fn is_require_object_coercible_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::RequireObjectCoercible { .. }))
}

/// Whether the decoded `operation` reads or writes a named field (`GetField`, `SetField`).
pub fn is_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::GetField { .. } | Operation::SetField { .. }))
}

/// Whether the decoded `operation` keeps every object shape it touches: a `this` or capture load, or an
/// element read or write.
pub fn keeps_object_shape_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| {
        matches!(
            op,
            Operation::LoadThis { .. }
                | Operation::LoadCapture { .. }
                | Operation::ElementRead { .. }
                | Operation::ElementReadOperand { .. }
                | Operation::ElementWrite { .. }
        )
    })
}

/// Whether the decoded `operation` is an unconditional jump (`Jump`).
pub fn is_jump_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::Jump))
}

/// Whether the decoded `operation` stores a named field (`SetField`).
pub fn is_set_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::SetField { .. }))
}

/// Whether the decoded `operation` stores an element (`ElementWrite`).
pub fn is_element_write_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::ElementWrite { .. }))
}

/// Whether the decoded `operation` loads a capture (`LoadCapture`).
pub fn is_load_capture_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::LoadCapture { .. }))
}

/// Whether the decoded `operation` stores a capture (`StoreCapture`).
pub fn is_store_capture_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::StoreCapture { .. }))
}

/// Whether the decoded `operation` is a call spreading a rest parameter (`SpreadCall` with `Passing::Rest`).
pub fn is_rest_spread_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::SpreadCall { passing: Passing::Rest, .. }))
}

/// Whether the decoded `operation` names a function (`SetFunctionName`, a class protocol step).
pub fn is_set_function_name_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| {
        matches!(op, Operation::Protocol { step: Protocol::Class(ClassStep::SetFunctionName { .. }), .. })
    })
}

/// Whether the decoded `operation` defines a named class field (`DefineField`).
pub fn is_define_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| {
        matches!(op, Operation::Protocol { step: Protocol::Class(ClassStep::DefineField { .. }), .. })
    })
}

/// Whether the decoded `operation` reads a named field (`GetField`).
pub fn is_get_field_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::GetField { .. }))
}

/// Whether the decoded `operation` is a local increment or decrement (`IncDecLocal`).
pub fn is_inc_dec_local_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::IncDecLocal { .. }))
}

/// Whether the decoded `operation` branches: an unconditional jump, a truthiness jump, a comparison jump or a counted loop.
pub fn is_branch_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| {
        matches!(
            op,
            Operation::Jump | Operation::JumpIf { .. } | Operation::CompareJump { .. } | Operation::CountedLoop { .. }
        )
    })
}

/// Whether the decoded `operation` is a `super(...)` call (`SuperCall`).
pub fn is_super_call_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::SuperCall { .. }))
}

/// Whether `instruction` is an operator or a comparison jump, whose B and C operands it reads as values
/// (`Binary`, `CompareJump`): the reads a register-kind flow may prove.
pub fn reads_operator_operands(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Binary) || means(instruction, Meaning::CompareJump)
}

/// Where the value `instruction` writes to its result register comes from, as a register-kind flow derives its
/// kind (`result_source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultSource {
    /// The program constant at this index (`LoadConst`).
    Constant(usize),
    /// A copy of this register (`Move`).
    Copy(Register),
    /// This register stepped by one (`IncDec`), unless the step targets a numeric local.
    Step(Register),
    /// An operator on its operands (`Binary`), unless it targets a numeric local.
    Operator,
}

/// The source of the value `instruction` writes to its result register, where it is one a register-kind flow
/// reads (`ResultSource`); `None` for any other instruction.
pub fn result_source(instruction: WideInstruction) -> Option<ResultSource> {
    let local = instruction.numeric_local_target().is_some();
    if means(instruction, Meaning::LoadConst) {
        Some(ResultSource::Constant(instruction.constant_index()))
    } else if means(instruction, Meaning::Move) {
        Some(ResultSource::Copy(instruction.register_b()))
    } else if means(instruction, Meaning::IncDec) && !local {
        Some(ResultSource::Step(instruction.register_b()))
    } else if means(instruction, Meaning::Binary) && !local {
        Some(ResultSource::Operator)
    } else {
        None
    }
}

/// How a decoded operation interacts with the interpreter frame (`frame_effect`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameEffect {
    /// Reads/writes registers, local slots, or branches without heap or suspension effects.
    RegisterRow,
    /// Reads/writes heap objects, constants, captures, numbers, or suspends cleanly via frame helpers.
    FrameRow,
    /// Requires the interpreter's general loop or out-of-frame handling.
    GeneralLoop,
}

/// The frame effect category of `operation`.
pub fn frame_effect<W, P>(operation: &Operation<W, P>) -> FrameEffect {
    match operation {
        Operation::Move { .. }
        | Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. }
        | Operation::Jump
        | Operation::JumpIf { .. }
        | Operation::CountedLoop { .. } => FrameEffect::RegisterRow,
        Operation::LoadConst { .. }
        | Operation::LoadCapture { .. }
        | Operation::StoreCapture { .. }
        | Operation::Number(_)
        | Operation::CountedLoop { .. }
        | Operation::CompareJump { .. }
        | Operation::ElementRead { .. }
        | Operation::ElementWrite { .. }
        | Operation::GetField { .. }
        | Operation::SetField { .. }
        | Operation::LoadLocalChecked { .. }
        | Operation::StoreLocalChecked { .. }
        | Operation::LoadName { .. }
        | Operation::GlobalTypeof { .. }
        | Operation::Void { .. }
        | Operation::Return { .. }
        | Operation::Throw { .. }
        | Operation::Suspend {
            kind: crate::staged::Suspension::Await | crate::staged::Suspension::Yield { .. },
            ..
        } => FrameEffect::FrameRow,
        Operation::InitializeLocal { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::RequireObjectCoercible { .. } |
        Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
        Operation::TypeofIndex { .. } | Operation::TypeofTest { .. } |
        Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
        Operation::AddSite { .. } | Operation::NamingSite { .. } | Operation::InstanceOf { .. } |
        Operation::DirectArray { .. } | Operation::ArrayLength { .. } |
        Operation::TypedLength { .. } | Operation::ArrayAppend { .. } |
        Operation::Allocate { .. } | Operation::SuperConstArrayObject2 { .. } |
        Operation::DefineElement { .. } | Operation::Safepoint { .. } |
        Operation::GuardIdentity { .. } | Operation::GuardRealm { .. } |
        Operation::GuardDeclared { .. } | Operation::GuardPrototype { .. } |
        Operation::GuardShape { .. } | Operation::GuardStores { .. } |
        Operation::BackEdge { .. } | Operation::IndexSetHelper { .. } | Operation::Unary { .. } |
        Operation::PropertyKey { .. } | Operation::Equality { .. } | Operation::Binary { .. } |
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
        Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
        Operation::CloneEnv { .. } | Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } | Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } | Operation::Protocol { .. } |
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. } |
        Operation::FieldStoreMiss { .. } | Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } | Operation::StringCaseIndex { .. } |
        Operation::Suspend { .. } | Operation::Nop { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => FrameEffect::GeneralLoop,
    }
}

/// Whether the decoded `operation` is a register row run on the frame: a register move, a plain local access or a jump.
pub fn is_register_row_operation<W, P>(operation: &Operation<W, P>) -> bool {
    frame_effect(operation) == FrameEffect::RegisterRow
}

/// Whether the decoded `operation` is a named field store a loop region admits: every `SetField` but a strict
/// one to `this`.
pub fn is_admitted_store_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| {
        matches!(op, Operation::SetField { strict, base, .. } if !(*strict && base.is_none()))
    })
}

/// Whether the decoded `operation` is a by-name read with no receiver (`LoadName`).
pub fn is_bare_load_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::LoadName { receiver: None, .. }))
}

/// Whether the decoded `operation` stores a binding: a capture store, or a global write that does not initialize.
pub fn is_binding_store_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| {
        matches!(
            op,
            Operation::StoreCapture { .. } | Operation::GlobalWrite { initialize: false, .. }
        )
    })
}

/// Whether the decoded `operation` reads or writes a capture (`LoadCapture`, `StoreCapture`).
pub fn is_capture_access_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::LoadCapture { .. } | Operation::StoreCapture { .. }))
}

/// Whether the decoded `operation` reads an element of a register base (`ElementRead`).
pub fn is_element_read_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::ElementRead { .. }))
}

/// Whether the decoded `operation` reads a global name's `typeof` (`GlobalTypeof`).
pub fn is_global_typeof_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::GlobalTypeof { .. }))
}

/// Whether the decoded `operation` does nothing (`Nop`).
pub fn is_nop_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::Nop { .. }))
}

/// Whether the decoded `operation` is a by-name read of a call's receiver (`LoadName` with a receiver).
pub fn is_receiver_load_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| matches!(op, Operation::LoadName { receiver: Some(_), .. }))
}

/// Whether the decoded `operation` returns (`Return`).
pub fn is_return_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    returned_register(operation).is_some()
}

/// Whether the decoded `operation` is a checked local row, admitted only on a frame whose slots are its own
/// plain locals (`LoadLocalChecked`, `StoreLocalChecked`, `InitializeLocal`).
#[inline(always)]
pub fn needs_plain_locals<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    operation.is_some_and(|op| {
        matches!(
            op,
            Operation::LoadLocalChecked { .. }
                | Operation::StoreLocalChecked { .. }
                | Operation::InitializeLocal { .. }
        )
    })
}

#[cfg(test)]
mod borrowed_tests;
