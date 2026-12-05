//! Which staged operation an instruction denotes, asked without its operand tables.
//!
//! `Operation::decode` needs the tier's constants for a `LoadConst` and its call records for a
//! call, and declines a few forms it leaves to the tier. A tier that only asks *which* operation
//! an instruction is (to pick a path, to scan a loop for effects) asks here instead of naming
//! opcodes: the semantics own the mapping from records to meanings, every tier reads it.

use super::frame_arm::{FrameArm, frame_arm};
use super::protocol_values::ValueStep;
use super::{DecodeContext, NumberOperation, Operation, Protocol, Suspension};
use crate::bytecode::{
    Class, FieldLayout, InstructionField, Op, REGISTER_MASK, Register, Traits, WideInstruction,
};
use crate::vm::operations::NumberArithmetic;

/// A family of staged operations. One record can mean more than one (a compare-jump is also a
/// conditional jump), so a tier asks `means(instruction, meaning)` for each it cares about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Meaning {
    /// `Operation::LoadConst`, whatever the constant.
    LoadConst,
    /// A call through its forms (`Operation::Call`), not a construction.
    Call,
    /// A construction (`new`, `super(...)`).
    Construct,
    /// `NumberOperation::IncDec` and its local-slot form.
    IncDec,
    /// Any unary operator.
    Unary,
    /// Any binary operator record (arithmetic, bitwise, relational, equality).
    Binary,
    /// `throw`.
    Throw,
    /// A name read that throws where the name is unbound (`LoadName` outside `typeof`).
    ThrowingNameLoad,
    /// A jump taken on a value's truth or a comparison (`JumpIf`, `CompareJump`).
    ConditionalJump,
    /// A named field read or store.
    NamedFieldAccess,
    /// A local-slot read.
    LoadLocal,
    /// A local-slot store.
    StoreLocal,
    /// A store to a `var` binding.
    StoreVarBinding,
    /// A binding's temporal-dead-zone initialization.
    InitializeTdz,
    /// An `arguments[i]` read.
    ArgumentGet,
    /// An `arguments.length` read: the count the function's calls pass.
    ArgumentsLength,
    /// `SetFunctionName`.
    SetFunctionName,
    /// A register-to-register move.
    Move,
    /// An instruction that does nothing.
    Nop,
    /// An unconditional jump.
    Jump,
    /// A jump taken on one value's truth (`JumpIf`).
    TruthJump,
    /// A jump taken on a binary comparison (`CompareJump`).
    CompareJump,
    /// A binary operator of the numeric lowering: `Binary` and its Number forms (`NumericAdd`,
    /// `NumericMultiply`), whose operator `binary_operator` names.
    NumericBinary,
    /// A unary operator of the numeric lowering (`Unary`), whose operator `unary_operator` names.
    NumericUnary,
    /// A Wasm branch table (`WasmBranchTable`), which `Wasm` jump decoding reads as a `BranchTable` (`wasm_flow`).
    BranchTable,
    /// A method call through its receiver register (`CallMethod`), whose method site `Invocation::method` reads.
    MethodCall,
    /// `NumericAdd` and `NumericMultiply`: the Number arithmetic of their own operator, which `decode_generic` reads
    /// with `Binary`'s operation.
    NumericArithmetic,
    /// A string-case index over a constant table (`StringCaseIndex`), which `decode_lane` reads.
    StringCaseIndex,
}

/// Whether `instruction` denotes an operation of `meaning`.
#[inline(always)]
pub fn means(instruction: impl std::borrow::Borrow<WideInstruction>, meaning: Meaning) -> bool {
    let op = instruction.borrow().op();
    match meaning {
        Meaning::LoadConst => op.is_load_const(),
        Meaning::Call => op.is_call(),
        Meaning::Construct => op.class() == Class::Construct,
        Meaning::IncDec => op.is_inc_dec(),
        Meaning::Unary => op.is_unary(),
        Meaning::Binary => op.is_binary(),
        Meaning::Throw => op.is_throw(),
        Meaning::ThrowingNameLoad => op.is_throwing_name_load(),
        Meaning::ConditionalJump => op.is_js_conditional_jump(),
        Meaning::NamedFieldAccess => op.is_named_field_access(),
        Meaning::LoadLocal => op.class() == Class::LoadLocal,
        Meaning::StoreLocal => op.class() == Class::StoreLocal,
        Meaning::StoreVarBinding => op.class() == Class::StoreVarBinding,
        Meaning::InitializeTdz => op.class() == Class::InitializeTdz,
        Meaning::ArgumentGet => op.class() == Class::ArgumentGet,
        Meaning::ArgumentsLength => op.class() == Class::ArgumentsLength,
        Meaning::SetFunctionName => op.class() == Class::SetFunctionName,
        Meaning::Move => op.class() == Class::Move,
        Meaning::Nop => op.class() == Class::Nop,
        Meaning::Jump => op.class() == Class::Jump,
        Meaning::TruthJump => matches!(op.class(), Class::JumpTrue | Class::JumpFalse),
        Meaning::CompareJump => op.class() == Class::JumpBinaryFalse,
        Meaning::NumericBinary => {
            op.js_denotation() == crate::bytecode::JsDenotation::NumericBinary
        }
        Meaning::NumericUnary => op.js_denotation() == crate::bytecode::JsDenotation::NumericUnary,
        Meaning::BranchTable => op.class() == Class::WasmBranchTable,
        Meaning::MethodCall => op.class() == Class::CallMethod,
        Meaning::NumericArithmetic => matches!(frame_arm(op), FrameArm::NumericArith),
        Meaning::StringCaseIndex => op.is_string_case_index(),
    }
}

/// Whether the record of `op` carries an operand feedback byte (`operand_feedback`): the loop arms that read
/// one (`frame_arm`, the one opcode-to-arm map): the generic and numeric arithmetic and the element accesses.
#[inline(always)]
pub const fn records_operand_feedback(op: Op) -> bool {
    matches!(
        frame_arm(op),
        FrameArm::Binary | FrameArm::NumericArith | FrameArm::GetIndex | FrameArm::SetIndex
    )
}

/// Whether the rows of `op` complete Number steps past int32 themselves (a double, an int32 overflow, a `% 0`), so its
/// feedback byte notes their operands where they complete (`operand_feedback::note_unless_int32`): the arithmetic arms of
/// `records_operand_feedback`, whose element arms note element kinds instead.
#[inline(always)]
pub const fn records_number_operands(op: Op) -> bool {
    matches!(frame_arm(op), FrameArm::Binary | FrameArm::NumericArith)
}

/// The staged operation a record decodes to, with no constants or sites resolved: what a tier's
/// analysis asks of a record instead of naming its opcode (`Operation::decode`).
#[inline]
pub fn decoded(instruction: impl std::borrow::Borrow<WideInstruction>) -> Option<Operation<(), ()>> {
    Operation::decode(*instruction.borrow(), DecodeContext::EMPTY)
}

/// The staged operation a record performs, whatever completion its result flags ask (a result
/// that also returns from the frame or writes `this`): what an analysis asks of a record when the
/// question is the operation, not how the frame completes. `decoded` declines a flagged record,
/// whose row a tier makes through its completion.
#[inline]
pub fn performed(instruction: impl std::borrow::Borrow<WideInstruction>) -> Option<Operation<(), ()>> {
    let instruction = *instruction.borrow();
    let plain = if instruction.op().field_layout(InstructionField::A) == FieldLayout::ResultRegister {
        WideInstruction::new(
            instruction.op(),
            instruction.a() & REGISTER_MASK,
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        )
    } else {
        instruction
    };
    decoded(plain)
}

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
pub fn is_binary(instruction: WideInstruction) -> bool {
    // A record that also completes the frame (`return a * b`) has no plain decode; it is a binary
    // record by the staged meaning, whatever operation its plain form decodes to.
    match decoded(instruction) {
        Some(Operation::Equality { .. } | Operation::Binary { .. }) => true,
        Some(_) => false,
        None => means(
            instruction,
            Meaning::Binary,
        ),
    }
}

/// A binary arithmetic operation whose operator `binary_operator` names: the equality row or the
/// VM's operator of a `Binary` record.
pub fn is_binary_arithmetic(instruction: WideInstruction) -> bool {
    // As `is_binary`: a completing record is one by the staged meaning (`Meaning::NumericBinary`), and so is
    // a plain one that decodes to its Number operation (`numeric::binary_operation`): `a * b`, `x | 0`.
    match decoded(instruction) {
        Some(Operation::Equality { .. } | Operation::Binary { .. }) => true,
        Some(Operation::Number(_)) => means(
            instruction,
            Meaning::NumericBinary,
        ),
        Some(_) => false,
        None => means(
            instruction,
            Meaning::NumericBinary,
        ),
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
            | Operation::Number(NumberOperation::BitwiseNot { .. }),
        ) => true,
        _ => false,
    }
}

/// A numeric increment or decrement (`IncDec`), into a register or a numeric local.
pub fn is_inc_dec(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::IncDec { .. }) | Operation::IncDecLocal { .. }) => {
            true
        }
        _ => false,
    }
}

/// A conversion to a numeric value (`ToNumeric`).
pub fn is_to_numeric(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::ToNumeric { .. })) => true,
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
pub fn is_move(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Move { .. }) => true,
        _ => false,
    }
}

/// A read of a capture (`LoadCapture`), whose result flags the decode takes as none.
pub fn is_load_capture(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadCapture { .. }) => true,
        _ => false,
    }
}

/// A read of `this` (`LoadThis`).
pub fn is_load_this(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadThis { .. }) => true,
        _ => false,
    }
}

/// An unconditional jump (`Jump`).
pub fn is_jump(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Jump) => true,
        _ => false,
    }
}

/// A jump on a register's truthiness, taken where the register is truthy (`JumpTrue`).
pub fn is_jump_true(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::JumpIf { taken, .. }) => taken,
        _ => false,
    }
}

/// A jump on a register's truthiness, taken where the register is falsy (`JumpFalse`).
pub fn is_jump_false(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::JumpIf { taken, .. }) => !taken,
        _ => false,
    }
}

/// A return of a register (`Return`).
pub fn is_return(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Return { .. }) => true,
        _ => false,
    }
}

/// The record of a return of `register` (`Return`), built with the same operands a return record carries.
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
    means(
        instruction,
        Meaning::NumericBinary,
    )
}

/// A unary operation of the numeric lowering (the catalog's numeric-unary denotation), as `is_numeric_binary`.
#[inline(always)]
pub fn is_numeric_unary(instruction: WideInstruction) -> bool {
    means(
        instruction,
        Meaning::NumericUnary,
    )
}

/// A call through its forms (`Call`), not a construction: `Construct` decodes to the same call
/// operation, so the record's class narrows it.
pub fn is_call(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Call(_)) => means(instruction, Meaning::Call),
        _ => false,
    }
}

/// A construction (`Construct`), plain or `super(...)`.
pub fn is_construct(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Call(_) | Operation::SuperCall { .. }) => means(instruction, Meaning::Construct),
        _ => false,
    }
}

/// An instruction that runs another function's body: a call of any form, a method call, or a construction. A
/// compiled unit that holds one may cross into another body where it does not inline it.
pub fn enters_body(instruction: WideInstruction) -> bool {
    [Meaning::Call, Meaning::MethodCall, Meaning::Construct]
        .into_iter()
        .any(|meaning| means(instruction, meaning))
}

/// A plain call or construction record of any form, decoded or not, read from the catalog's `PLAIN_CALL` and
/// `CONSTRUCTION` rows. Unlike `is_call` and `is_construct`, it includes the eval-flag forms those exclude.
pub fn is_call_record(instruction: WideInstruction) -> bool {
    let traits = instruction.op().traits();
    traits.has(Traits::PLAIN_CALL) || traits.has(Traits::CONSTRUCTION)
}

/// An element read `base[key]` (`GetIndex`), over a register base or a frame-local base.
pub fn is_get_index(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::ElementRead { .. } | Operation::ElementReadOperand { .. }) => true,
        _ => false,
    }
}

/// A read of a local binding whole, checked for initialization (`LoadLocal`).
pub fn is_load_local(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadLocalChecked { .. }) => true,
        _ => false,
    }
}

/// A check that a register is not `null` or `undefined` before destructuring (`RequireObjectCoercible`).
pub fn is_require_object_coercible(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::RequireObjectCoercible { .. }) => true,
        _ => false,
    }
}

/// The async iterator of a value (`GetAsyncIterator`).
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
pub fn is_numeric_add(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::Arithmetic {
            operation: NumberArithmetic::Add,
            ..
        })) => means(instruction, Meaning::NumericArithmetic),
        _ => false,
    }
}

/// A Number multiplication (`NumericMultiply`): the Number `*` the record's operator field names.
pub fn is_numeric_multiply(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::Arithmetic {
            operation: NumberArithmetic::Multiply,
            ..
        })) => means(instruction, Meaning::NumericArithmetic),
        _ => false,
    }
}

/// A suspension of the activation (`Operation::Suspend`: `await`, `yield`, `yield*`). No opcode is
/// named `Suspend`; the three suspension opcodes decode to this operation.
pub fn is_suspend(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Suspend { .. }) => true,
        _ => false,
    }
}

/// An `await` (`Suspend` of `Suspension::Await`), which resumes with the result of the value in its register B.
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
pub fn is_iterator_cleanup_push(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::IteratorCleanupPush { .. }) => true,
        _ => false,
    }
}

/// Pops the innermost iterator cleanup record (`IteratorCleanupPop`).
pub fn is_iterator_cleanup_pop(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::IteratorCleanupPop) => true,
        _ => false,
    }
}

/// An iteration result checked to be an object (`RequireIteratorResult`).
pub fn is_require_iterator_result(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::RequireIteratorResult { .. }) => true,
        _ => false,
    }
}
