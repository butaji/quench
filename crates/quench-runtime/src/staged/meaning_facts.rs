//! Staged queries the facts tier code asks instead of naming opcodes or matching `Operation` variants.
//! The instruction queries read `meaning::means`, the operation queries test a decoded `Operation` the
//! tier already holds, so the semantics own every variant the facts tier looks at.

use super::meaning::{Meaning, means};
pub use super::meaning_instructions::*;
pub use super::meaning_parts::*;
use super::protocol_classes::ClassStep;
use super::{Comparison, NumberOperation, Operation, Passing, Protocol};
use crate::bytecode::{FieldLookup, Operand, Register, Traits, WideInstruction};
use crate::staged::numeric::{
    ArithmeticMode, ArithmeticOperation, BitwiseOperation, IncDecOperation, IntCaseOperation,
    RemainderOperation, ToNumericOperation,
};
use crate::vm::operations::{NumberArithmetic, NumberBitwise};

mod value_body;
pub use value_body::{ValueStep, value_step};

/// Whether `instruction` denotes a comparison jump (`CompareJump`, `JumpBinaryFalse`).
pub fn is_compare_jump(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::CompareJump)
}

/// Whether the decoded `operation` is a comparison jump (`CompareJump`).
pub fn is_compare_jump_operation<W, P>(operation: Option<&Operation<W, P>>) -> bool {
    matches!(operation, Some(Operation::CompareJump { .. }))
}

/// The comparison and operands a decoded comparison jump (`CompareJump`) makes, where `operation` is one.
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
        _ => None,
    }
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

/// The destination, source, `TYPEOF_NAMES` index and negation of a decoded `typeof` test (`TypeofTest`).
pub fn typeof_test_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, u64, bool)> {
    match operation {
        Some(Operation::TypeofTest {
            destination,
            source,
            index,
            negated,
        }) => Some((*destination, *source, *index, *negated)),
        _ => None,
    }
}

/// The operator, destination and operands of a decoded Number arithmetic row, where `operation` is one.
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
        _ => None,
    }
}

/// The operator, destination and operands of a decoded Number bitwise row, where `operation` is one.
pub fn numeric_bitwise_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(NumberBitwise, Register, Operand, Operand)> {
    match operation {
        Some(Operation::Number(NumberOperation::Bitwise(BitwiseOperation {
            operation,
            destination,
            left,
            right,
        }))) => Some((*operation, *destination, *left, *right)),
        _ => None,
    }
}

/// The left and right operands of a decoded canonical remainder (`%`, not its floor form), where `operation` is one.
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

/// The register a decoded Number increment steps in place (`register++`, its destination the source), where
/// `operation` is one.
pub fn incremented_in_place<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IncDec(IncDecOperation {
            destination,
            source,
            decrement: false,
            ..
        }))) if destination == source => Some(*destination),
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

/// The register an `await` reads its value from, where `operation` is one.
pub fn awaited_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Suspend {
            kind: super::Suspension::Await,
            value,
            ..
        }) => Some(*value),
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

/// The constant-pool index a `LoadConst` record loads, where `instruction` is one: decoding it
/// needs the tier's pool (`Operation::LoadConst`), so an analysis without one reads the index.
pub fn loaded_constant_index(instruction: WideInstruction) -> Option<usize> {
    means(instruction, Meaning::LoadConst).then(|| instruction.constant_index())
}

/// The atom and cache site of a by-name global read (`LoadName`, `LoadNameCall`), where `instruction` is one.
pub fn loaded_name_site(instruction: WideInstruction) -> Option<(u32, u16)> {
    match Operation::<(), ()>::decode_load_name(instruction, ())? {
        Operation::LoadName { atom, site, .. } => Some((atom, site)),
        _ => None,
    }
}

/// The function a `MakeClosure` record makes a closure of, where `instruction` is one.
pub fn made_closure_function(instruction: WideInstruction) -> Option<u32> {
    instruction
        .op()
        .traits()
        .has(Traits::MAKES_CLOSURE)
        .then(|| instruction.closure_function_index())
}

/// The lookup a decoded `GetField` reads, where `operation` is one.
pub fn read_field_lookup<W, P>(operation: Option<&Operation<W, P>>) -> Option<FieldLookup> {
    match operation {
        Some(Operation::GetField { lookup, .. }) => Some(*lookup),
        _ => None,
    }
}

/// The record a `Jump` continues at, where `instruction` is one.
pub fn jump_destination(instruction: WideInstruction) -> Option<usize> {
    jump_target_of(instruction, Meaning::Jump)
}

/// The record a comparison jump (`CompareJump`) takes its jump to, where `instruction` is one.
pub fn compare_jump_target(instruction: WideInstruction) -> Option<usize> {
    jump_target_of(instruction, Meaning::CompareJump)
}

fn jump_target_of(instruction: WideInstruction, meaning: Meaning) -> Option<usize> {
    means(instruction, meaning).then(|| instruction.jump_target() as usize)
}

/// The register a decoded increment or decrement reads (`IncDec`, into a register or a numeric
/// local), where `operation` is one.
pub fn inc_dec_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(
            Operation::Number(NumberOperation::IncDec(IncDecOperation { source, .. }))
            | Operation::IncDecLocal { source, .. },
        ) => Some(*source),
        _ => None,
    }
}

/// The destination, base and key registers of a decoded for-in element read (`EnumeratedGet`), where it is one.
pub fn enumerated_read_registers<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, Register)> {
    match operation {
        Some(Operation::EnumeratedGet {
            destination,
            base,
            key,
            ..
        }) => Some((*destination, *base, *key)),
        _ => None,
    }
}

/// The object register, value register and atom of a decoded field definition (`DefineField`), where it is one.
pub fn defined_field<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, u32)> {
    match operation {
        Some(Operation::Protocol {
            step: Protocol::Class(ClassStep::DefineField { atom, .. }),
            operands: [Some(value), Some(object)],
            ..
        }) => Some((*object, *value, *atom)),
        _ => None,
    }
}

/// The stored value and base registers of a named field store (`SetField`), where `instruction` is one.
pub fn field_store_registers(instruction: WideInstruction) -> Option<(Register, Register)> {
    instruction
        .op()
        .is_set_field()
        .then(|| (instruction.register_a(), instruction.register_b()))
}

/// The register a decoded `Move` copies, where `operation` is one.
pub fn copied_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Move { source, .. }) => Some(*source),
        _ => None,
    }
}

/// The register a truth jump (`JumpTrue`, `JumpFalse`) tests, where `operation` is one.
pub fn jump_tested_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::JumpIf { register, .. }) => Some(*register),
        _ => None,
    }
}

/// The base and key operands of an element read (`ElementRead`, `ElementReadOperand`).
pub fn element_read_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Operand, Operand)> {
    match operation {
        Some(Operation::ElementRead { base, key, .. }) => Some((Operand::register(*base), *key)),
        Some(Operation::ElementReadOperand { base, key, .. }) => Some((*base, *key)),
        _ => None,
    }
}

/// The object register a `ForInStart` reads its key iterator from, where `operation` is one.
pub fn for_in_started_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Protocol {
            step: Protocol::ForInStart,
            operands: [_, object],
            ..
        }) => *object,
        _ => None,
    }
}

/// The register a `GetAsyncIterator` reads its value from, where `operation` is one.
pub fn async_iterable_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Protocol {
            step: Protocol::Value(crate::staged::protocol_values::ValueStep::GetAsyncIterator),
            operands: [_, source],
            ..
        }) => *source,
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
        | Operation::JumpIf { .. } => FrameEffect::RegisterRow,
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
