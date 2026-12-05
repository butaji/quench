//! Staged queries the facts tier code asks instead of naming opcodes or matching `Operation` variants.
//! The instruction queries read `meaning::means`, the operation queries test a decoded `Operation` the
//! tier already holds, so the semantics own every variant the facts tier looks at.
//! The parts and kinds of decoded rows live in `meaning_parts`, the instruction-level meanings in
//! `meaning_instructions`; both are re-exported here, the one path tiers ask.

pub use super::meaning_instructions::*;
pub use super::meaning_parts::*;

use super::protocol_classes::ClassStep;
use super::{NumberOperation, Operation, Passing, Protocol};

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

/// The register a Number conversion to a numeric value reads (`ToNumeric`), where `operation` is one.
pub fn to_numeric_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::ToNumeric { source, .. })) => Some(*source),
        _ => None,
    }
}

/// Whether the decoded `operation` throws its operand (`Throw`).
pub fn is_throw_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::Throw { .. }))
}

/// The register an iterator result check reads (`RequireIteratorResult`), where `operation` is one.
pub fn iterator_result_checked<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::RequireIteratorResult { register }) => Some(*register),
        _ => None,
    }
}

/// The iterator a loop's cleanup entry holds (`IteratorCleanupPush`), where `operation` is one.
pub fn iterator_cleanup_pushed<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::IteratorCleanupPush { iterator, .. }) => Some(*iterator),
        _ => None,
    }
}

/// Whether the decoded `operation` suspends its activation on an `await`.
pub fn is_await_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Suspend {
            kind: super::Suspension::Await,
            ..
        })
    )
}

/// Whether the decoded `operation` drops a loop's iterator cleanup entry (`IteratorCleanupPop`).
pub fn is_iterator_cleanup_pop_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::IteratorCleanupPop))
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
            step: Protocol::Literal(
                super::protocol_literals::LiteralStep::DefinePropertyRecord { .. }
            ),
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
        Some(
            Operation::StoreCapture { .. }
                | Operation::GlobalWrite {
                    initialize: false,
                    ..
                }
        )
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

/// Whether the decoded `operation` reads an element of a register base (`ElementRead`).
pub fn is_element_read_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::ElementRead { .. }))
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
