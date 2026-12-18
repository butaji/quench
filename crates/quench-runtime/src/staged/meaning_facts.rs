//! Staged queries the facts tier code asks instead of naming opcodes or matching `Operation` variants.
//! The instruction queries read `meaning::means`, the operation queries test a decoded `Operation` the
//! tier already holds, so the semantics own every variant the facts tier looks at. A decoded
//! record's registers, constants and lookups are read here once, never from its raw fields.

use super::meaning::{Meaning, means};
pub use super::meaning_instructions::*;
pub use super::meaning_parts::*;
pub use super::captures::is_capture_access_operation;
use super::meaning_queries::op_predicates;
use super::protocol_classes::ClassStep;
use super::{NumberOperation, Operation, Passing, Protocol};
use crate::bytecode::WideInstruction;

mod fields;
mod flow;
mod numbers;
mod slots;
mod value_body;
pub use fields::*;
pub use flow::*;
pub use numbers::*;
pub use slots::*;
pub use value_body::{ValueStep, value_step};

/// The rest-view fact of a record, projected before operand decoding.
#[cfg(not(stencil_build))]
#[inline]
pub fn spreads_rest_view(instruction: WideInstruction) -> bool {
    matches!(super::spread::passing(instruction), Some(Passing::Rest))
}

/// Whether `instruction` denotes a comparison jump (`CompareJump`, `JumpBinaryFalse`).
pub(crate) fn is_compare_jump(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::CompareJump)
}

op_predicates! {
    operation {
        /// Whether the decoded `operation` is a comparison jump (`CompareJump`).
        pub is_compare_jump_operation = Operation::CompareJump { .. },
        /// Whether the decoded `operation` loads a constant (`LoadConst`).
        pub is_load_const_operation = Operation::LoadConst { .. },
        /// Whether the decoded `operation` copies a register (`Move`).
        pub is_move_operation = Operation::Move { .. },
        /// Whether the decoded `operation` is a Number increment or decrement (`IncDec`).
        pub is_number_inc_dec_operation = Operation::Number(NumberOperation::IncDec(_)),
        /// Whether the decoded `operation` is a Number conversion to a numeric value (`ToNumeric`).
        pub is_to_numeric_operation = Operation::Number(NumberOperation::ToNumeric(_)),
        /// Whether the decoded `operation` checks a register is not `null` or `undefined` (`RequireObjectCoercible`).
        pub is_require_object_coercible_operation = Operation::RequireObjectCoercible { .. },
        /// Whether the decoded `operation` reads or writes a named field (`GetField`, `SetField`).
        pub is_field_operation = Operation::GetField { .. } | Operation::SetField { .. },
        /// Whether the decoded `operation` keeps every object shape it touches: a `this` or capture load, or an
        /// element read or write.
        pub keeps_object_shape_operation = Operation::LoadThis { .. }
            | Operation::LoadCapture { .. }
            | Operation::ElementRead { .. }
            | Operation::ElementReadOperand { .. }
            | Operation::ElementWrite { .. },
        /// Whether the decoded `operation` is an unconditional jump (`Jump`).
        pub is_jump_operation = Operation::Jump,
        /// Whether the decoded `operation` stores a named field (`SetField`).
        pub is_set_field_operation = Operation::SetField { .. },
        /// Whether the decoded `operation` stores an element (`ElementWrite`).
        pub is_element_write_operation = Operation::ElementWrite { .. },
        /// Whether the decoded `operation` loads a capture (`LoadCapture`).
        pub is_load_capture_operation = Operation::LoadCapture { .. },
        /// Whether the decoded `operation` stores a capture (`StoreCapture`).
        pub is_store_capture_operation = Operation::StoreCapture { .. },
        /// Whether the decoded `operation` is a call spreading a rest parameter (`SpreadCall` with `Passing::Rest`).
        pub is_rest_spread_operation = Operation::SpreadCall { passing: Passing::Rest, .. },
        /// Whether the decoded `operation` defines a named class field (`DefineField`).
        pub is_define_field_operation = Operation::Protocol {
            step: Protocol::Class(ClassStep::DefineField { .. }),
            ..
        },
        /// Whether the decoded `operation` reads a named field (`GetField`).
        pub is_get_field_operation = Operation::GetField { .. },
        /// Whether the decoded `operation` is a local increment or decrement (`IncDecLocal`).
        pub is_inc_dec_local_operation = Operation::IncDecLocal { .. },
        /// Whether the decoded `operation` branches: an unconditional jump, a truthiness jump, a comparison jump or a counted loop.
        pub is_branch_operation = Operation::Jump
            | Operation::JumpIf { .. }
            | Operation::CompareJump { .. }
            | Operation::CountedLoop(_),
        /// Whether the decoded `operation` is a `super(...)` call (`SuperCall`).
        pub is_super_call_operation = Operation::SuperCall { .. },
        /// Whether the decoded `operation` is a checked local row, admitted only on a frame whose slots are its own
        /// plain locals (`LoadLocalChecked`, `StoreLocalChecked`, `InitializeLocal`).
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        pub needs_plain_locals = Operation::LoadLocalChecked { .. }
            | Operation::StoreLocalChecked { .. }
            | Operation::InitializeLocal { .. },
        /// Whether the decoded `operation` is a by-name read with no receiver (`LoadName`).
        pub is_bare_load_operation = Operation::LoadName { receiver: None, .. },
        /// Whether the decoded `operation` stores a binding: a capture store, or a global write that does not initialize.
        pub is_binding_store_operation = Operation::StoreCapture { .. }
            | Operation::GlobalWrite { initialize: false, .. },
        /// Whether the decoded `operation` reads an element of a register base (`ElementRead`).
        pub is_element_read_operation = Operation::ElementRead { .. },
        /// Whether the decoded `operation` reads a global name's `typeof` (`GlobalTypeof`).
        pub is_global_typeof_operation = Operation::GlobalTypeof { .. },
        /// Whether the decoded `operation` does nothing (`Nop`).
        pub is_nop_operation = Operation::Nop,
        /// Whether the decoded `operation` is a by-name read of a call's receiver (`LoadName` with a receiver).
        pub is_receiver_load_operation = Operation::LoadName { receiver: Some(_), .. },
    }
}

/// Whether `instruction` is an operator or a comparison jump, whose B and C operands it reads as values
/// (`Binary`, `CompareJump`): the reads a register-kind flow may prove.
pub fn reads_operator_operands(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Binary) || means(instruction, Meaning::CompareJump)
}

/// Depth and slot of a `LoadCapture` operation.
pub fn capture_read_location<W, P>(operation: Option<&Operation<W, P>>) -> Option<(u16, u16)> {
    match operation? {
        Operation::LoadCapture { depth, slot, .. } => Some((*depth, *slot)),
        _ => None,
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

/// The frame effect category of `operation`: a register row, a frame row, else a general loop row.
pub fn frame_effect<W, P>(operation: &Operation<W, P>) -> FrameEffect {
    match operation {
        Operation::Move { .. }
        | Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. }
        | Operation::Jump
        | Operation::JumpIf { .. }
        | Operation::CountedLoop(_) => FrameEffect::RegisterRow,
        Operation::LoadConst { .. }
        | Operation::LoadCapture { .. }
        | Operation::StoreCapture { .. }
        | Operation::Number(_)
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
        _ => FrameEffect::GeneralLoop,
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

/// Whether the decoded `operation` returns (`Return`).
pub fn is_return_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    returned_register(operation).is_some()
}

#[cfg(test)]
mod borrowed_tests;
