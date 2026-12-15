//! Instruction-level meaning queries: what a record means (`meaning::means`) or decodes to, asked of
//! the record itself before the tier holds a decoded row.

use crate::bytecode::Atom;
use super::meaning::{Meaning, means};
use super::{Operation, Suspension};
use crate::bytecode::{Register, WideInstruction};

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
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::CountedLoop { .. } |
        Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::LoadName { .. } | Operation::Void { .. } |
        Operation::Unary { .. } | Operation::PropertyKey { .. } | Operation::Equality { .. } |
        Operation::Binary { .. } | Operation::LoadEnvLocal { .. } |
        Operation::StoreEnvLocal { .. } | Operation::ArgumentsLength { .. } |
        Operation::ArgumentGet { .. } | Operation::CloneEnv { .. } |
        Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
        Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
        Operation::Protocol { .. } | Operation::ForInNext { .. } |
        Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
        Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
        Operation::StringCaseIndex { .. } | Operation::Suspend { .. } | Operation::Nop { .. } |
        Operation::GetField { .. } | Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. } |
        Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::ElementWrite { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => None,
    }
}

/// Whether `instruction` is a by-name read (`LoadName`, or a call's `LoadNameCall`) of a global name.
#[cfg(not(stencil_build))]
pub(crate) fn is_load_name(instruction: WideInstruction) -> bool {
    loaded_name_atom(instruction).is_some()
}

/// The atom a by-name read of a global name reads, where `instruction` is one (`is_load_name`).
#[cfg(not(stencil_build))]
pub fn loaded_name_atom(instruction: WideInstruction) -> Option<Atom> {
    match Operation::<(), ()>::decode_load_name(instruction, ())? {
        Operation::LoadName { atom, .. } => Some(atom),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::CountedLoop { .. } |
        Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::Void { .. } | Operation::Unary { .. } |
        Operation::PropertyKey { .. } | Operation::Equality { .. } | Operation::Binary { .. } |
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
        Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
        Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
        Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
        Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
        Operation::Protocol { .. } | Operation::ForInNext { .. } |
        Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
        Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
        Operation::StringCaseIndex { .. } | Operation::Suspend { .. } | Operation::Nop { .. } |
        Operation::GetField { .. } | Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. } |
        Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::ElementWrite { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => None,
    }
}

/// Whether `instruction` is a by-name read (`LoadName`) that takes no receiver.
#[cfg(not(stencil_build))]
pub(crate) fn is_receiverless_load_name(instruction: WideInstruction) -> bool {
    Operation::<(), ()>::decode_load_name(instruction, ())
        .and_then(|op| op.as_load_name())
        .is_some_and(|fields| fields.receiver.is_none())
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

/// Whether `instruction` is a binary operator (`Binary`), by its meaning.
pub(crate) fn is_binary_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Binary)
}

/// The raw `NumericArithmetic` meaning of `instruction`.
pub fn denotes_numeric_arithmetic(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::NumericArithmetic)
}

/// The raw `SetFunctionName` meaning of `instruction`.
pub fn denotes_set_function_name(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::SetFunctionName)
}

/// The raw `BranchTable` meaning of `instruction`: a dense int switch, planned as a compare tree.
pub fn denotes_branch_table(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::BranchTable)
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
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::CountedLoop { .. } |
        Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::LoadName { .. } | Operation::Void { .. } |
        Operation::Unary { .. } | Operation::PropertyKey { .. } | Operation::Equality { .. } |
        Operation::Binary { .. } | Operation::LoadEnvLocal { .. } |
        Operation::StoreEnvLocal { .. } | Operation::ArgumentsLength { .. } |
        Operation::ArgumentGet { .. } | Operation::CloneEnv { .. } |
        Operation::GlobalTypeof { .. } | Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } | Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } | Operation::Protocol { .. } |
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. } |
        Operation::FieldStoreMiss { .. } | Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } | Operation::StringCaseIndex { .. } |
        Operation::Suspend { .. } | Operation::Nop { .. } | Operation::GetField { .. } |
        Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. } |
        Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::ElementWrite { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => None,
    }
}

/// Whether `instruction` reads or writes a frame local that capture layout may move into the
/// environment: a checked local load or store (`LoadLocal`, `StoreLocal`).
pub fn is_relocatable_local_access(instruction: WideInstruction) -> bool {
    Operation::<u64, ()>::of(instruction).is_some_and(|op| {
        matches!(
            op,
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. }
        )
    })
}
