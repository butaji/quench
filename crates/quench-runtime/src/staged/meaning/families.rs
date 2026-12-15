//! The family queries of the compiled tiers: each asks the staged operation a record denotes (`decoded`,
//! `performed`) or its meaning (`means`), so no tier names an opcode to answer it.

use super::{Meaning, decoded, means, performed};
use crate::bytecode::{Op, Register, Traits, WideInstruction};
use crate::staged::numeric::ArithmeticOperation;
use crate::staged::{NumberOperation, Operation};
use crate::vm::operations::NumberArithmetic;

// The family queries of the compiled tiers: each asks the operation the record performs, so a
// decoded operation outside the family is an exact no and a record with no staged operation is
// no member of any family. The staged decode owns them; no tier names the operations itself.

/// A `JumpBinaryFalse`: a branch where the comparison of its two operands fails.
#[inline(always)]
pub(crate) fn is_jump_binary_false(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_compare_jump().is_some())
}

/// A read of a binding by name (`LoadName`, `LoadNameCall`, `LoadNameTypeof`): the catalog's
/// `loads_name`. The name reads are proved rows (`decode_load_name`), which take a proof, so
/// the name read is classified through that decode, and `typeof` through the global-typeof row.
#[inline]
pub fn loads_name(instruction: WideInstruction) -> bool {
    if Operation::<(), ()>::decode_load_name(instruction, ()).is_some() {
        return true;
    }
    performed(instruction).is_some_and(|op| op.as_global_typeof().is_some())
}

/// A binary operation of two operands (`Binary`): its equality row or the VM's operator.
#[inline]
pub(crate) fn is_binary(instruction: WideInstruction) -> bool {
    // A record that also completes the frame (`return a * b`) has no plain decode; it is a binary
    // record by the staged meaning, whatever operation its plain form decodes to.
    match decoded(instruction) {
        Some(op) => matches!(op, Operation::Equality { .. } | Operation::Binary { .. }),
        None => means(instruction, Meaning::Binary),
    }
}

/// A binary arithmetic operation whose operator `binary_operator` names: the equality row or the
/// VM's operator of a `Binary` record.
pub(crate) fn is_binary_arithmetic(instruction: WideInstruction) -> bool {
    // As `is_binary`: a completing record is one by the staged meaning (`Meaning::NumericBinary`), and so is
    // a plain one that decodes to its Number operation (`numeric::binary_operation`): `a * b`, `x | 0`.
    let Some(op) = decoded(instruction) else {
        return means(instruction, Meaning::NumericBinary);
    };
    match op {
        Operation::Equality { .. } | Operation::Binary { .. } => true,
        Operation::Number(_) => means(instruction, Meaning::NumericBinary),
        _ => false,
    }
}

/// A unary operation (`Unary`): a logical not, a `typeof` index, `void` or a bitwise not.
pub(crate) fn is_unary(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| {
        matches!(
            op,
            Operation::LogicalNot { .. }
                | Operation::TypeofIndex { .. }
                | Operation::Void { .. }
                | Operation::Unary { .. }
        ) || op
            .as_number()
            .is_some_and(|number| matches!(number.0, NumberOperation::BitwiseNot(_)))
    })
}

/// A numeric increment or decrement (`IncDec`), into a register or a numeric local.
#[inline]
pub fn is_inc_dec(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| {
        matches!(op, Operation::IncDecLocal { .. })
            || op
                .as_number()
                .is_some_and(|number| matches!(number.0, NumberOperation::IncDec(_)))
    })
}

/// A conversion to a numeric value (`ToNumeric`).
#[inline]
pub fn is_to_numeric(instruction: WideInstruction) -> bool {
    performed(instruction)
        .and_then(Operation::as_number)
        .is_some_and(|number| matches!(number.0, NumberOperation::ToNumeric(_)))
}

/// A named property read (`GetField`).
#[inline(always)]
pub(crate) fn is_get_field(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_get_field().is_some())
}

/// A copy of a register into another (`Move`).
#[inline]
pub fn is_move(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_move().is_some())
}

/// A read of a capture (`LoadCapture`), whose result flags the decode takes as none.
#[inline]
pub fn is_load_capture(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_load_capture().is_some())
}

/// A read of `this` (`LoadThis`).
#[inline]
pub(crate) fn is_load_this(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_load_this().is_some())
}

/// An unconditional jump (`Jump`).
#[inline]
pub fn is_jump(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_jump().is_some())
}

/// A jump on a register's truthiness, taken where the register is truthy (`JumpTrue`).
#[inline]
pub fn is_jump_true(instruction: WideInstruction) -> bool {
    performed(instruction)
        .and_then(|op| op.as_jump_if())
        .is_some_and(|fields| fields.taken)
}

/// A jump on a register's truthiness, taken where the register is falsy (`JumpFalse`).
#[inline]
pub fn is_jump_false(instruction: WideInstruction) -> bool {
    performed(instruction)
        .and_then(|op| op.as_jump_if())
        .is_some_and(|fields| !fields.taken)
}

/// The record of a return of `register` (`Return`), built with the same operands a return record carries.
#[inline]
pub fn return_instruction(register: Register) -> WideInstruction {
    WideInstruction::new(Op::Return, register, Register::from_raw(0), Register::from_raw(0), 0)
}

/// The record of a copy of `source` into `destination` (`Move`).
pub fn move_instruction(destination: Register, source: Register) -> WideInstruction {
    WideInstruction::new(Op::Move, destination, source, Register::from_raw(0), 0)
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

/// The jumps, returns, capture reads and constant loads a stitched inline admits (`stitchable`). A return
/// of no values is not one: its decode declines it (`Vm::settle_return_count`).
fn stitchable_control(instruction: WideInstruction) -> bool {
    is_jump(instruction)
        || (instruction.op().is_return() && !instruction.returns_no_values())
        || is_load_capture(instruction)
        || Operation::<(), ()>::decode_constant_load(instruction).is_some()
}

/// A store of a binding by name (`StoreName`), which the global store row decodes.
#[inline]
pub fn stores_name(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_global_write().is_some())
}

/// A binary operation of the numeric lowering (the catalog's numeric-binary denotation): the catalog's property
/// of the opcode, which `numeric_binary` rows and the stage admit by their operator.
#[inline(always)]
pub(crate) fn is_numeric_binary(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::NumericBinary)
}

/// A unary operation of the numeric lowering (the catalog's numeric-unary denotation), as `is_numeric_binary`.
#[inline(always)]
pub(crate) fn is_numeric_unary(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::NumericUnary)
}

/// A call through its forms (`Call`), not a construction: `Construct` decodes to the same call
/// operation, so the record's class narrows it.
#[inline]
pub(crate) fn is_call(instruction: WideInstruction) -> bool {
    performed(instruction)
        .and_then(|op| op.as_call())
        .is_some_and(|_| means(instruction, Meaning::Call))
}

/// The register a call (`is_call`) names its callee by; `None` for any other record.
#[inline]
pub fn callee_register(instruction: WideInstruction) -> Option<Register> {
    is_call(instruction).then(|| instruction.register_b())
}

/// A plain call or construction record of any form, decoded or not, read from the catalog's `PLAIN_CALL` and
/// `CONSTRUCTION` rows. Unlike `is_call` and `is_construct`, it includes the eval-flag forms those exclude.
#[inline]
pub fn is_call_record(instruction: WideInstruction) -> bool {
    let traits = instruction.op().traits();
    traits.has(Traits::PLAIN_CALL) || traits.has(Traits::CONSTRUCTION)
}

/// A Number addition (`NumericAdd`): the Number `+` the record's operator field names.
#[inline]
pub fn is_numeric_add(instruction: WideInstruction) -> bool {
    match performed(instruction).and_then(Operation::as_number).map(|number| number.0) {
        Some(NumberOperation::Arithmetic(ArithmeticOperation {
            operation: NumberArithmetic::Add,
            ..
        })) => means(instruction, Meaning::NumericArithmetic),
        _ => false,
    }
}

/// A Number multiplication (`NumericMultiply`): the Number `*` the record's operator field names.
#[inline]
pub fn is_numeric_multiply(instruction: WideInstruction) -> bool {
    match performed(instruction).and_then(Operation::as_number).map(|number| number.0) {
        Some(NumberOperation::Arithmetic(ArithmeticOperation {
            operation: NumberArithmetic::Multiply,
            ..
        })) => means(instruction, Meaning::NumericArithmetic),
        _ => false,
    }
}

/// Pushes an iterator's cleanup record (`IteratorCleanupPush`).
#[inline]
pub fn is_iterator_cleanup_push(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_iterator_cleanup_push().is_some())
}

/// Pops the innermost iterator cleanup record (`IteratorCleanupPop`).
#[inline]
pub fn is_iterator_cleanup_pop(instruction: WideInstruction) -> bool {
    performed(instruction).is_some_and(|op| op.as_iterator_cleanup_pop().is_some())
}
