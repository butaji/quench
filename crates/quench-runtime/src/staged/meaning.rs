//! Which staged operation an instruction denotes, asked without its operand tables.
//!
//! `Operation::decode` needs the tier's constants for a `LoadConst` and its call records for a
//! call, and declines a few forms it leaves to the tier. A tier that only asks *which* operation
//! an instruction is (to pick a path, to scan a loop for effects) asks here instead of naming
//! opcodes: the semantics own the mapping from records to meanings, every tier reads it.

use super::frame_arm::{FrameArm, frame_arm};
use super::{DecodeContext, Operation};
use crate::bytecode::{Class, FieldLayout, InstructionField, Op, REGISTER_MASK, WideInstruction};

/// Every `Operation` variant as one or-pattern: the fallback arm of each decision on an operation. Explicit arms
/// come first and the fallback names every variant, so a new variant fails to compile at each decision until it
/// is routed there.
macro_rules! operation_variants {
    () => {
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. }
        | Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. }
        | Operation::Jump { .. } | Operation::CountedLoop { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. }
        | Operation::LoadCallee { .. } | Operation::Number { .. }
        | Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. }
        | Operation::LogicalNot { .. } | Operation::TypeofIndex { .. }
        | Operation::TypeofTest { .. } | Operation::TypeofString { .. }
        | Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. }
        | Operation::InstanceOf { .. } | Operation::DirectArray { .. }
        | Operation::ArrayLength { .. } | Operation::TypedLength { .. }
        | Operation::ArrayAppend { .. } | Operation::Allocate { .. }
        | Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. }
        | Operation::Safepoint { .. } | Operation::GuardIdentity { .. }
        | Operation::GuardRealm { .. } | Operation::GuardDeclared { .. }
        | Operation::GuardPrototype { .. } | Operation::GuardShape { .. }
        | Operation::GuardStores { .. } | Operation::BackEdge { .. }
        | Operation::IndexSetHelper { .. } | Operation::LoadName { .. }
        | Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. }
        | Operation::Equality { .. } | Operation::Binary { .. }
        | Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. }
        | Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. }
        | Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. }
        | Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. }
        | Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. }
        | Operation::Protocol { .. } | Operation::ForInNext { .. }
        | Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. }
        | Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. }
        | Operation::StringCaseIndex { .. } | Operation::Suspend { .. } | Operation::Nop { .. }
        | Operation::GetField { .. } | Operation::SetField { .. } | Operation::StoreField { .. }
        | Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. }
        | Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. }
        | Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. }
        | Operation::ElementRead { .. } | Operation::ElementReadOperand { .. }
        | Operation::IncDecLocal { .. } | Operation::ElementWrite { .. }
        | Operation::LoadCapture { .. } | Operation::StoreCapture { .. }
        | Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. }
        | Operation::WasmJump { .. } | Operation::BranchTable { .. }
        | Operation::WasmState { .. } | Operation::WasmAccess { .. }
        | Operation::WasmVector { .. } | Operation::Prologue { .. }
        | Operation::BodyEntry { .. }
    };
}
pub(crate) use operation_variants;

/// Every `Meaning` as one or-pattern: the fallback arm of each group's routing, so a new meaning fails to compile in
/// every group until it is routed.
macro_rules! meaning_variants {
    () => {
        Meaning::LoadConst
            | Meaning::Call
            | Meaning::Construct
            | Meaning::IncDec
            | Meaning::Unary
            | Meaning::Binary
            | Meaning::Throw
            | Meaning::ConditionalJump
            | Meaning::NamedFieldAccess
            | Meaning::LoadLocal
            | Meaning::StoreLocal
            | Meaning::StoreVarBinding
            | Meaning::InitializeTdz
            | Meaning::ArgumentGet
            | Meaning::ArgumentsLength
            | Meaning::SetFunctionName
            | Meaning::Move
            | Meaning::Nop
            | Meaning::Jump
            | Meaning::TruthJump
            | Meaning::CompareJump
            | Meaning::NumericBinary
            | Meaning::NumericUnary
            | Meaning::BranchTable
            | Meaning::MethodCall
            | Meaning::NumericArithmetic
            | Meaning::StringCaseIndex
    };
}

#[path = "meaning/families.rs"]
mod families;
pub use families::*;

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

/// Whether `instruction` denotes an operation of `meaning`. Each meaning belongs to one group of
/// `Meaning`'s variants (operators, invocations, slots, flow), and the group answers it.
#[inline(always)]
pub fn means(instruction: impl std::borrow::Borrow<WideInstruction>, meaning: Meaning) -> bool {
    let op = instruction.borrow().op();
    match meaning {
        Meaning::IncDec
        | Meaning::Unary
        | Meaning::Binary
        | Meaning::NumericBinary
        | Meaning::NumericUnary
        | Meaning::NumericArithmetic
        | Meaning::StringCaseIndex => operator_means(op, meaning),
        Meaning::LoadConst
        | Meaning::Call
        | Meaning::Construct
        | Meaning::Throw
        | Meaning::SetFunctionName
        | Meaning::MethodCall => invocation_means(op, meaning),
        Meaning::NamedFieldAccess
        | Meaning::LoadLocal
        | Meaning::StoreLocal
        | Meaning::StoreVarBinding
        | Meaning::InitializeTdz
        | Meaning::ArgumentGet
        | Meaning::ArgumentsLength => slot_means(op, meaning),
        Meaning::ConditionalJump
        | Meaning::Move
        | Meaning::Nop
        | Meaning::Jump
        | Meaning::TruthJump
        | Meaning::CompareJump
        | Meaning::BranchTable => flow_means(op, meaning),
    }
}

/// The operator meanings of `means`: unary, binary and increment forms and their Number lowerings, and string case indexes.
#[inline(always)]
#[allow(unreachable_patterns)]
fn operator_means(op: Op, meaning: Meaning) -> bool {
    match meaning {
        Meaning::IncDec => op.is_inc_dec(),
        Meaning::Unary => op.is_unary(),
        Meaning::Binary => op.is_binary(),
        Meaning::NumericBinary => {
            op.js_denotation() == crate::bytecode::JsDenotation::NumericBinary
        }
        Meaning::NumericUnary => op.js_denotation() == crate::bytecode::JsDenotation::NumericUnary,
        Meaning::NumericArithmetic => matches!(frame_arm(op), FrameArm::NumericArith),
        Meaning::StringCaseIndex => op.is_string_case_index(),
        meaning_variants!() => unreachable!("`means` routes each meaning to its group"),
    }
}

/// The invocation meanings of `means`: calls, constructions and their method forms, function naming, constant loads and throws.
#[inline(always)]
#[allow(unreachable_patterns)]
fn invocation_means(op: Op, meaning: Meaning) -> bool {
    match meaning {
        Meaning::LoadConst => op.is_load_const(),
        Meaning::Call => op.is_call(),
        Meaning::Construct => op.class() == Class::Construct,
        Meaning::Throw => op.is_throw(),
        Meaning::SetFunctionName => op.class() == Class::SetFunctionName,
        Meaning::MethodCall => op.class() == Class::CallMethod,
        meaning_variants!() => unreachable!("`means` routes each meaning to its group"),
    }
}

/// The slot meanings of `means`: local and binding reads and stores, arguments and named fields.
#[inline(always)]
#[allow(unreachable_patterns)]
fn slot_means(op: Op, meaning: Meaning) -> bool {
    match meaning {
        Meaning::NamedFieldAccess => op.is_named_field_access(),
        Meaning::LoadLocal => op.class() == Class::LoadLocal,
        Meaning::StoreLocal => op.class() == Class::StoreLocal,
        Meaning::StoreVarBinding => op.class() == Class::StoreVarBinding,
        Meaning::InitializeTdz => op.class() == Class::InitializeTdz,
        Meaning::ArgumentGet => op.class() == Class::ArgumentGet,
        Meaning::ArgumentsLength => op.class() == Class::ArgumentsLength,
        meaning_variants!() => unreachable!("`means` routes each meaning to its group"),
    }
}

/// The flow meanings of `means`: jumps, truth and comparison branches, register moves and nops.
#[inline(always)]
#[allow(unreachable_patterns)]
fn flow_means(op: Op, meaning: Meaning) -> bool {
    match meaning {
        Meaning::ConditionalJump => op.is_js_conditional_jump(),
        Meaning::Move => op.class() == Class::Move,
        Meaning::Nop => op.class() == Class::Nop,
        Meaning::Jump => op.class() == Class::Jump,
        Meaning::TruthJump => matches!(op.class(), Class::JumpTrue | Class::JumpFalse),
        Meaning::CompareJump => op.class() == Class::JumpBinaryFalse,
        Meaning::BranchTable => op.class() == Class::WasmBranchTable,
        meaning_variants!() => unreachable!("`means` routes each meaning to its group"),
    }
}

/// Whether the record of `op` carries an operand feedback byte (`operand_feedback`): the loop arms that read
/// one (`frame_arm`, the one opcode-to-arm map): the generic and numeric arithmetic, the element accesses and the
/// named field stores, whose byte holds the kinds of the value they store.
#[inline(always)]
pub const fn records_operand_feedback(op: Op) -> bool {
    matches!(
        frame_arm(op),
        FrameArm::Binary
            | FrameArm::NumericArith
            | FrameArm::GetIndex
            | FrameArm::SetIndex
            | FrameArm::FieldStore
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
pub fn decoded(
    instruction: impl std::borrow::Borrow<WideInstruction>,
) -> Option<Operation<(), ()>> {
    Operation::decode(*instruction.borrow(), DecodeContext::EMPTY)
}

/// The staged operation a record performs, whatever completion its result flags ask (a result
/// that also returns from the frame or writes `this`): what an analysis asks of a record when the
/// question is the operation, not how the frame completes. `decoded` declines a flagged record,
/// whose row a tier makes through its completion.
#[inline]
pub fn performed(
    instruction: impl std::borrow::Borrow<WideInstruction>,
) -> Option<Operation<(), ()>> {
    let instruction = *instruction.borrow();
    let plain = if instruction.op().field_layout(InstructionField::A) == FieldLayout::ResultRegister
    {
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

/// An instruction that runs another function's body: a call of any form, a method call, or a construction. A
/// compiled unit that holds one may cross into another body where it does not inline it.
pub fn enters_body(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Call)
        || means(instruction, Meaning::MethodCall)
        || means(instruction, Meaning::Construct)
}
