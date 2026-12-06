//! The family queries of the compiled tiers: each asks the staged operation a record denotes (`decoded`,
//! `performed`) or its meaning (`means`), so no tier names an opcode to answer it.

use super::{Meaning, decoded, means, performed};
use crate::bytecode::{Op, Register, Traits, WideInstruction};
use crate::staged::numeric::{
    ArithmeticOperation, BitwiseNotOperation, IncDecOperation, ToNumericOperation,
};
use crate::staged::protocol_values::ValueStep;
use crate::staged::{NumberOperation, Operation, Protocol, Suspension};
use crate::vm::operations::NumberArithmetic;

// The family queries of the compiled tiers: each asks the operation the record performs, so a
// decoded operation outside the family is an exact no and a record with no staged operation is
// no member of any family. The staged decode owns them; no tier names the operations itself.

/// A `JumpBinaryFalse`: a branch where the comparison of its two operands fails.
#[inline(always)]
pub fn is_jump_binary_false(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::CompareJump { .. }) => true,
        _ => false,
    }
}

/// A read of a binding by name (`LoadName`, `LoadNameCall`, `LoadNameTypeof`): the catalog's
/// `loads_name`. The name reads are proved rows (`decode_load_name`), which take a proof, so
/// the name read is classified through that decode, and `typeof` through the global-typeof row.
#[inline]
pub fn loads_name(instruction: WideInstruction) -> bool {
    if Operation::<(), ()>::decode_load_name(instruction, ()).is_some() {
        return true;
    }
    match performed(instruction) {
        Some(Operation::GlobalTypeof { .. }) => true,
        _ => false,
    }
}

/// A binary operation of two operands (`Binary`): its equality row or the VM's operator.
#[inline]
pub fn is_binary(instruction: WideInstruction) -> bool {
    // A record that also completes the frame (`return a * b`) has no plain decode; it is a binary
    // record by the staged meaning, whatever operation its plain form decodes to.
    match decoded(instruction) {
        Some(Operation::Equality { .. } | Operation::Binary { .. }) => true,
        Some(_) => false,
        None => means(instruction, Meaning::Binary),
    }
}

/// A binary arithmetic operation whose operator `binary_operator` names: the equality row or the
/// VM's operator of a `Binary` record.
pub fn is_binary_arithmetic(instruction: WideInstruction) -> bool {
    // As `is_binary`: a completing record is one by the staged meaning (`Meaning::NumericBinary`), and so is
    // a plain one that decodes to its Number operation (`numeric::binary_operation`): `a * b`, `x | 0`.
    match decoded(instruction) {
        Some(Operation::Equality { .. } | Operation::Binary { .. }) => true,
        Some(Operation::Number(_)) => means(instruction, Meaning::NumericBinary),
        Some(_) => false,
        None => means(instruction, Meaning::NumericBinary),
    }
}

/// A unary operation (`Unary`): a logical not, a `typeof` index, `void` or a bitwise not.
pub fn is_unary(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(
            Operation::LogicalNot { .. }
            | Operation::TypeofIndex { .. }
            | Operation::Void { .. }
            | Operation::Unary { .. }
            | Operation::Number(NumberOperation::BitwiseNot(BitwiseNotOperation { .. })),
        ) => true,
        _ => false,
    }
}

/// A numeric increment or decrement (`IncDec`), into a register or a numeric local.
#[inline]
pub fn is_inc_dec(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(
            Operation::Number(NumberOperation::IncDec(IncDecOperation { .. }))
            | Operation::IncDecLocal { .. },
        ) => true,
        _ => false,
    }
}

/// A conversion to a numeric value (`ToNumeric`).
#[inline]
pub fn is_to_numeric(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::ToNumeric(ToNumericOperation { .. }))) => true,
        _ => false,
    }
}

/// A named property read (`GetField`).
#[inline(always)]
pub fn is_get_field(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::GetField { .. }) => true,
        _ => false,
    }
}

/// A copy of a register into another (`Move`).
#[inline]
pub fn is_move(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Move { .. }) => true,
        _ => false,
    }
}

/// A read of a capture (`LoadCapture`), whose result flags the decode takes as none.
#[inline]
pub fn is_load_capture(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadCapture { .. }) => true,
        _ => false,
    }
}

/// A read of `this` (`LoadThis`).
#[inline]
pub fn is_load_this(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadThis { .. }) => true,
        _ => false,
    }
}

/// An unconditional jump (`Jump`).
#[inline]
pub fn is_jump(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Jump) => true,
        _ => false,
    }
}

/// A jump on a register's truthiness, taken where the register is truthy (`JumpTrue`).
#[inline]
pub fn is_jump_true(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::JumpIf { taken, .. }) => taken,
        _ => false,
    }
}

/// A jump on a register's truthiness, taken where the register is falsy (`JumpFalse`).
#[inline]
pub fn is_jump_false(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::JumpIf { taken, .. }) => !taken,
        _ => false,
    }
}

/// A return of a register (`Return`).
#[inline]
pub fn is_return(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Return { .. }) => true,
        _ => false,
    }
}

/// The record of a return of `register` (`Return`), built with the same operands a return record carries.
#[inline]
pub fn return_instruction(register: Register) -> WideInstruction {
    WideInstruction::new(Op::Return, register, 0, 0, 0)
}

/// A record a stitched inline admits: a register move, a conversion to a number, a constant load,
/// a binary or unary operation, an increment or decrement, a jump, a return or a capture read.
pub fn stitchable(instruction: WideInstruction) -> bool {
    is_move(instruction)
        || is_to_numeric(instruction)
        || is_binary_arithmetic(instruction)
        || is_inc_dec(instruction)
        || is_unary(instruction)
        || is_jump_binary_false(instruction)
        || is_jump_true(instruction)
        || is_jump_false(instruction)
        || stitchable_control(instruction)
}

/// The jumps, returns, capture reads and constant loads a stitched inline admits (`stitchable`).
fn stitchable_control(instruction: WideInstruction) -> bool {
    is_jump(instruction)
        || is_return(instruction)
        || is_load_capture(instruction)
        || Operation::<(), ()>::decode_constant_load(instruction).is_some()
}

/// A store of a binding by name (`StoreName`), which the global store row decodes.
#[inline]
pub fn stores_name(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::GlobalWrite { .. }) => true,
        _ => false,
    }
}

/// A binary operation of the numeric lowering (the catalog's numeric-binary denotation): the catalog's property
/// of the opcode, which `numeric_binary` rows and the stage admit by their operator.
#[inline(always)]
pub fn is_numeric_binary(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::NumericBinary)
}

/// A unary operation of the numeric lowering (the catalog's numeric-unary denotation), as `is_numeric_binary`.
#[inline(always)]
pub fn is_numeric_unary(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::NumericUnary)
}

/// A call through its forms (`Call`), not a construction: `Construct` decodes to the same call
/// operation, so the record's class narrows it.
#[inline]
pub fn is_call(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Call(_)) => means(instruction, Meaning::Call),
        _ => false,
    }
}

/// A construction (`Construct`), plain or `super(...)`.
#[inline]
pub fn is_construct(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Call(_) | Operation::SuperCall { .. }) => {
            means(instruction, Meaning::Construct)
        }
        _ => false,
    }
}

/// A plain call or construction record of any form, decoded or not, read from the catalog's `PLAIN_CALL` and
/// `CONSTRUCTION` rows. Unlike `is_call` and `is_construct`, it includes the eval-flag forms those exclude.
#[inline]
pub fn is_call_record(instruction: WideInstruction) -> bool {
    let traits = instruction.op().traits();
    traits.has(Traits::PLAIN_CALL) || traits.has(Traits::CONSTRUCTION)
}

/// An element read `base[key]` (`GetIndex`), over a register base or a frame-local base.
#[inline]
pub fn is_get_index(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::ElementRead { .. } | Operation::ElementReadOperand { .. }) => true,
        _ => false,
    }
}

/// A read of a local binding whole, checked for initialization (`LoadLocal`).
#[inline]
pub fn is_load_local(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadLocalChecked { .. }) => true,
        _ => false,
    }
}

/// A check that a register is not `null` or `undefined` before destructuring (`RequireObjectCoercible`).
#[inline]
pub fn is_require_object_coercible(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::RequireObjectCoercible { .. }) => true,
        _ => false,
    }
}

/// The async iterator of a value (`GetAsyncIterator`).
#[inline]
pub fn is_get_async_iterator(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Protocol {
            step: Protocol::Value(ValueStep::GetAsyncIterator),
            ..
        }) => true,
        _ => false,
    }
}

/// A Number addition (`NumericAdd`): the Number `+` the record's operator field names.
#[inline]
pub fn is_numeric_add(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::Arithmetic(ArithmeticOperation {
            operation: NumberArithmetic::Add,
            ..
        }))) => means(instruction, Meaning::NumericArithmetic),
        _ => false,
    }
}

/// A Number multiplication (`NumericMultiply`): the Number `*` the record's operator field names.
#[inline]
pub fn is_numeric_multiply(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::Arithmetic(ArithmeticOperation {
            operation: NumberArithmetic::Multiply,
            ..
        }))) => means(instruction, Meaning::NumericArithmetic),
        _ => false,
    }
}

/// A suspension of the activation (`Operation::Suspend`: `await`, `yield`, `yield*`). No opcode is
/// named `Suspend`; the three suspension opcodes decode to this operation.
#[inline]
pub fn is_suspend(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Suspend { .. }) => true,
        _ => false,
    }
}

/// An `await` (`Suspend` of `Suspension::Await`), which resumes with the result of the value in its register B.
#[inline]
pub fn is_await(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Suspend {
            kind: Suspension::Await,
            ..
        }) => true,
        _ => false,
    }
}

/// Pushes an iterator's cleanup record (`IteratorCleanupPush`).
#[inline]
pub fn is_iterator_cleanup_push(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::IteratorCleanupPush { .. }) => true,
        _ => false,
    }
}

/// Pops the innermost iterator cleanup record (`IteratorCleanupPop`).
#[inline]
pub fn is_iterator_cleanup_pop(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::IteratorCleanupPop) => true,
        _ => false,
    }
}

/// An iteration result checked to be an object (`RequireIteratorResult`).
#[inline]
pub fn is_require_iterator_result(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::RequireIteratorResult { .. }) => true,
        _ => false,
    }
}
