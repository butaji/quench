//! Staged queries the facts tier code asks instead of naming opcodes or matching `Operation` variants.
//! The instruction queries read `meaning::means`, the operation queries test a decoded `Operation` the
//! tier already holds, so the semantics own every variant the facts tier looks at.

use super::meaning::{Meaning, means};
pub use super::meaning_instructions::*;
pub use super::meaning_parts::*;
use super::protocol_classes::ClassStep;
use super::{NumberOperation, Operation, Passing, Protocol};
use crate::bytecode::{FieldLookup, Register, WideInstruction};
use crate::staged::numeric::{
    ArithmeticOperation, IncDecOperation, IntCaseOperation, ToNumericOperation,
};
use crate::vm::operations::NumberArithmetic;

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
        Some(Operation::Number(NumberOperation::IntCase(IntCaseOperation {
            destination, ..
        }))) => Some(*destination),
        _ => None,
    }
}

/// Whether the decoded `operation` is a Number increment or decrement (`IncDec`).
pub fn is_number_inc_dec_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Number(NumberOperation::IncDec(
            IncDecOperation { .. }
        )))
    )
}

/// Whether the decoded `operation` is a Number conversion to a numeric value (`ToNumeric`).
pub fn is_to_numeric_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::Number(NumberOperation::ToNumeric(
            ToNumericOperation { .. }
        )))
    )
}

/// The register a Number conversion to a numeric value reads (`ToNumeric`), where `operation` is one.
pub fn to_numeric_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::ToNumeric(ToNumericOperation {
            source, ..
        }))) => Some(*source),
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

/// The register a decoded Number decrement steps in place (`register--`, its destination the source), where
/// `operation` is one.
pub fn decremented_in_place<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IncDec(IncDecOperation {
            destination,
            source,
            decrement: true,
            ..
        }))) if destination == source => Some(*destination),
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

/// Whether the decoded `operation` is a `super(...)` call (`SuperCall`).
pub fn is_super_call_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::SuperCall { .. }))
}

/// The register a decoded `Return` returns, where `operation` is one.
pub fn returned_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Return { source }) => Some(*source),
        _ => None,
    }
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

/// Whether the decoded `operation` reads, writes or initializes a checked local slot (`LoadLocalChecked`,
/// `StoreLocalChecked`, `InitializeLocal`): the rows a frame runs only over its own locals.
pub fn is_checked_local_operation<W, P>(operation: &Operation<W, P>) -> bool {
    matches!(
        operation,
        Operation::LoadLocalChecked { .. }
            | Operation::StoreLocalChecked { .. }
            | Operation::InitializeLocal { .. }
    )
}

/// Whether the decoded `operation` loads a constant into a register (`LoadConst`).
pub fn is_constant_load_operation<W, P>(operation: &Operation<W, P>) -> bool {
    matches!(operation, Operation::LoadConst { .. })
}

/// Whether the decoded `operation` is a register row run on the frame: a register move, a plain local access or a jump.
pub fn is_register_row_operation<W, P>(operation: &Operation<W, P>) -> bool {
    matches!(
        operation,
        Operation::Move { .. }
            | Operation::LoadLocalPlain { .. }
            | Operation::StoreLocalPlain { .. }
            | Operation::Jump
            | Operation::JumpIf { .. }
    )
}

/// Whether the general loop may run the decoded `operation` as its staged row before its arms
/// (`InterpreterFrame::step_row`): the register, local, constant, capture, Number, compare, property, name, `typeof`,
/// `void`, completion and suspension rows the frame may answer. A row it leaves runs the arm the operation's opcode has.
// AUDIT(TOD-2539 #71b) open work order (do it, then delete this comment; never delete it unfixed): Classify this arm by frame effect (what it does to the frame), not by grouping Move and LoadLocalPlain variant names.
pub fn is_frame_row_operation<W, P>(operation: &Operation<W, P>) -> bool {
    matches!(
        operation,
        Operation::Move { .. }
            | Operation::LoadLocalPlain { .. }
            | Operation::StoreLocalPlain { .. }
            | Operation::JumpIf { .. }
            | Operation::LoadConst { .. }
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
            }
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

/// Whether the decoded `operation` is a by-name read with no receiver (`LoadName`).
pub fn is_bare_load_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::LoadName { receiver: None, .. }))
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

/// Whether the decoded `operation` reads or writes a capture (`LoadCapture`, `StoreCapture`).
pub fn is_capture_access_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(
        operation,
        Some(Operation::LoadCapture { .. } | Operation::StoreCapture { .. })
    )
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

/// Whether the decoded `operation` reads an element of a register base (`ElementRead`).
pub fn is_element_read_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::ElementRead { .. }))
}

/// Whether the decoded `operation` reads a global name's `typeof` (`GlobalTypeof`).
pub fn is_global_typeof_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::GlobalTypeof { .. }))
}

/// Whether the decoded `operation` does nothing (`Nop`).
pub fn is_nop_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::Nop))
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
