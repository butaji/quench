//! The parts and kinds of decoded rows a tier reads instead of destructuring `Operation` variants: a
//! row's registers, operators and slots, and the classifications (`HeapRow`, ...) a tier
//! dispatches on.

use super::{NumberOperation, Operation, Protocol};
use crate::bytecode::Register;

/// The destination, `(depth, slot)` and root flag of the decoded `operation`, where it is a capture read.
pub fn capture_read<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, (u16, u16), bool)> {
    match operation {
        Some(Operation::LoadCapture {
            destination,
            depth,
            slot,
            root,
        }) => Some((*destination, (*depth, *slot), *root)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) | Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::StoreCapture { .. }) | Some(Operation::CompareJump { .. }) |
        Some(Operation::WasmFloat { .. }) | Some(Operation::WasmInt { .. }) |
        Some(Operation::WasmJump { .. }) | Some(Operation::BranchTable { .. }) |
        Some(Operation::WasmState { .. }) | Some(Operation::WasmAccess { .. }) |
        Some(Operation::WasmVector { .. }) | Some(Operation::Prologue { .. }) |
        Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The capture slot the decoded `operation` loads from the frame's own scope (a capture read at depth zero).
pub fn own_capture_slot<W, P>(operation: Option<&Operation<W, P>>) -> Option<u16> {
    capture_read(operation).and_then(|(_, (depth, slot), _)| (depth == 0).then_some(slot))
}

/// The Number arithmetic operator a decoded `operation` applies, where it is a Number arithmetic row.
pub fn number_arithmetic_operator<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::vm::operations::NumberArithmetic> {
    match operation {
        Some(Operation::Number(NumberOperation::Arithmetic(
            crate::staged::numeric::ArithmeticOperation { operation, .. },
        ))) => Some(*operation),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) | Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The Number bitwise operator a decoded `operation` applies, where it is a Number bitwise row.
pub fn number_bitwise_operator<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<crate::vm::operations::NumberBitwise> {
    match operation {
        Some(Operation::Number(NumberOperation::Bitwise(
            crate::staged::numeric::BitwiseOperation {
                operation,
                mode: crate::staged::numeric::ArithmeticMode::Canonical,
                ..
            },
        ))) => Some(*operation),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) | Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The branch register, the truthiness its `JumpIf` takes, and its truthiness rule.
#[inline(always)]
pub fn jump_if_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, bool, crate::staged::TruthRule)> {
    match operation {
        Some(Operation::JumpIf {
            register,
            taken,
            truth,
        }) => Some((*register, *taken, *truth)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::LoadThis { .. }) | Some(Operation::LoadCallee { .. }) |
        Some(Operation::Number { .. }) | Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) | Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The access a decoded `operation` makes to an array: `Some(true)` for an element read, `Some(false)` for an
/// element write or the object-coercible check before one, `None` for any other operation.
pub fn element_access_operation<W, P>(operation: Option<&Operation<W, P>>) -> Option<bool> {
    match operation? {
        Operation::ElementRead { .. } => Some(true),
        Operation::ElementWrite { .. } | Operation::RequireObjectCoercible { .. } => Some(false),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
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
        Operation::BackEdge { .. } | Operation::IndexSetHelper { .. } |
        Operation::LoadName { .. } | Operation::Void { .. } | Operation::Unary { .. } |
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
        Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => None,
    }
}

/// The base register of a decoded element read or write, where `operation` is one.
pub fn element_access_base<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::ElementRead { base, .. } | Operation::ElementWrite { base, .. }) => {
            Some(*base)
        }
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementReadOperand { .. }) | Some(Operation::IncDecLocal { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The source register a decoded `Throw` throws, where `operation` is one.
pub fn thrown_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Throw { source }) => Some(*source),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::ElementRead { .. }) |
        Some(Operation::ElementReadOperand { .. }) | Some(Operation::IncDecLocal { .. }) |
        Some(Operation::ElementWrite { .. }) | Some(Operation::LoadCapture { .. }) |
        Some(Operation::StoreCapture { .. }) | Some(Operation::CompareJump { .. }) |
        Some(Operation::WasmFloat { .. }) | Some(Operation::WasmInt { .. }) |
        Some(Operation::WasmJump { .. }) | Some(Operation::BranchTable { .. }) |
        Some(Operation::WasmState { .. }) | Some(Operation::WasmAccess { .. }) |
        Some(Operation::WasmVector { .. }) | Some(Operation::Prologue { .. }) |
        Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The array, element index and value of a decoded literal `DefineElement`, where `operation` is one.
pub fn define_element_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, u32, Register)> {
    match operation {
        Some(Operation::DefineElement {
            array,
            index,
            value,
        }) => Some((*array, *index, *value)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::Safepoint { .. }) |
        Some(Operation::GuardIdentity { .. }) | Some(Operation::GuardRealm { .. }) |
        Some(Operation::GuardDeclared { .. }) | Some(Operation::GuardPrototype { .. }) |
        Some(Operation::GuardShape { .. }) | Some(Operation::GuardStores { .. }) |
        Some(Operation::BackEdge { .. }) | Some(Operation::IndexSetHelper { .. }) |
        Some(Operation::LoadName { .. }) | Some(Operation::Void { .. }) |
        Some(Operation::Unary { .. }) | Some(Operation::PropertyKey { .. }) |
        Some(Operation::Equality { .. }) | Some(Operation::Binary { .. }) |
        Some(Operation::LoadEnvLocal { .. }) | Some(Operation::StoreEnvLocal { .. }) |
        Some(Operation::ArgumentsLength { .. }) | Some(Operation::ArgumentGet { .. }) |
        Some(Operation::CloneEnv { .. }) | Some(Operation::GlobalTypeof { .. }) |
        Some(Operation::SetFunctionName { .. }) | Some(Operation::GlobalWrite { .. }) |
        Some(Operation::GlobalLexicalLoad { .. }) | Some(Operation::GlobalLexicalStore { .. }) |
        Some(Operation::Protocol { .. }) | Some(Operation::ForInNext { .. }) |
        Some(Operation::EnumeratedGet { .. }) | Some(Operation::FieldStoreMiss { .. }) |
        Some(Operation::IteratorCleanupPush { .. }) | Some(Operation::IteratorCleanupPop { .. }) |
        Some(Operation::StringCaseIndex { .. }) | Some(Operation::Suspend { .. }) |
        Some(Operation::Nop { .. }) | Some(Operation::GetField { .. }) |
        Some(Operation::SetField { .. }) | Some(Operation::StoreField { .. }) |
        Some(Operation::FieldGetHost { .. }) | Some(Operation::FieldAdd { .. }) |
        Some(Operation::Delete { .. }) | Some(Operation::IndexGetHost { .. }) |
        Some(Operation::Call { .. }) | Some(Operation::SpreadCall { .. }) |
        Some(Operation::SuperCall { .. }) | Some(Operation::Return { .. }) |
        Some(Operation::Throw { .. }) | Some(Operation::ElementRead { .. }) |
        Some(Operation::ElementReadOperand { .. }) | Some(Operation::IncDecLocal { .. }) |
        Some(Operation::ElementWrite { .. }) | Some(Operation::LoadCapture { .. }) |
        Some(Operation::StoreCapture { .. }) | Some(Operation::CompareJump { .. }) |
        Some(Operation::WasmFloat { .. }) | Some(Operation::WasmInt { .. }) |
        Some(Operation::WasmJump { .. }) | Some(Operation::BranchTable { .. }) |
        Some(Operation::WasmState { .. }) | Some(Operation::WasmAccess { .. }) |
        Some(Operation::WasmVector { .. }) | Some(Operation::Prologue { .. }) |
        Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The destination and constant of a decoded `LoadConst`, where `operation` is one.
pub fn load_const_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, super::Constant)> {
    match operation {
        Some(Operation::LoadConst {
            destination,
            constant,
        }) => Some((*destination, *constant)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadLocalPlain { .. }) |
        Some(Operation::StoreLocalPlain { .. }) | Some(Operation::LoadLocalChecked { .. }) |
        Some(Operation::StoreLocalChecked { .. }) | Some(Operation::InitializeLocal { .. }) |
        Some(Operation::Jump { .. }) | Some(Operation::JumpIf { .. }) |
        Some(Operation::LoadThis { .. }) | Some(Operation::LoadCallee { .. }) |
        Some(Operation::Number { .. }) | Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) | Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The destination, source and truthiness rule of a decoded `LogicalNot`, where `operation` is one.
pub fn logical_not_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, crate::staged::TruthRule)> {
    match operation {
        Some(Operation::LogicalNot {
            destination,
            source,
            truth,
        }) => Some((*destination, *source, *truth)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::TypeofIndex { .. }) |
        Some(Operation::TypeofTest { .. }) | Some(Operation::TypeofString { .. }) |
        Some(Operation::IndexWrite { .. }) | Some(Operation::AddSite { .. }) |
        Some(Operation::NamingSite { .. }) | Some(Operation::InstanceOf { .. }) |
        Some(Operation::DirectArray { .. }) | Some(Operation::ArrayLength { .. }) |
        Some(Operation::TypedLength { .. }) | Some(Operation::ArrayAppend { .. }) |
        Some(Operation::Allocate { .. }) | Some(Operation::SuperConstArrayObject2 { .. }) |
        Some(Operation::DefineElement { .. }) | Some(Operation::Safepoint { .. }) |
        Some(Operation::GuardIdentity { .. }) | Some(Operation::GuardRealm { .. }) |
        Some(Operation::GuardDeclared { .. }) | Some(Operation::GuardPrototype { .. }) |
        Some(Operation::GuardShape { .. }) | Some(Operation::GuardStores { .. }) |
        Some(Operation::BackEdge { .. }) | Some(Operation::IndexSetHelper { .. }) |
        Some(Operation::LoadName { .. }) | Some(Operation::Void { .. }) |
        Some(Operation::Unary { .. }) | Some(Operation::PropertyKey { .. }) |
        Some(Operation::Equality { .. }) | Some(Operation::Binary { .. }) |
        Some(Operation::LoadEnvLocal { .. }) | Some(Operation::StoreEnvLocal { .. }) |
        Some(Operation::ArgumentsLength { .. }) | Some(Operation::ArgumentGet { .. }) |
        Some(Operation::CloneEnv { .. }) | Some(Operation::GlobalTypeof { .. }) |
        Some(Operation::SetFunctionName { .. }) | Some(Operation::GlobalWrite { .. }) |
        Some(Operation::GlobalLexicalLoad { .. }) | Some(Operation::GlobalLexicalStore { .. }) |
        Some(Operation::Protocol { .. }) | Some(Operation::ForInNext { .. }) |
        Some(Operation::EnumeratedGet { .. }) | Some(Operation::FieldStoreMiss { .. }) |
        Some(Operation::IteratorCleanupPush { .. }) | Some(Operation::IteratorCleanupPop { .. }) |
        Some(Operation::StringCaseIndex { .. }) | Some(Operation::Suspend { .. }) |
        Some(Operation::Nop { .. }) | Some(Operation::GetField { .. }) |
        Some(Operation::SetField { .. }) | Some(Operation::StoreField { .. }) |
        Some(Operation::FieldGetHost { .. }) | Some(Operation::FieldAdd { .. }) |
        Some(Operation::Delete { .. }) | Some(Operation::IndexGetHost { .. }) |
        Some(Operation::Call { .. }) | Some(Operation::SpreadCall { .. }) |
        Some(Operation::SuperCall { .. }) | Some(Operation::Return { .. }) |
        Some(Operation::Throw { .. }) | Some(Operation::ElementRead { .. }) |
        Some(Operation::ElementReadOperand { .. }) | Some(Operation::IncDecLocal { .. }) |
        Some(Operation::ElementWrite { .. }) | Some(Operation::LoadCapture { .. }) |
        Some(Operation::StoreCapture { .. }) | Some(Operation::CompareJump { .. }) |
        Some(Operation::WasmFloat { .. }) | Some(Operation::WasmInt { .. }) |
        Some(Operation::WasmJump { .. }) | Some(Operation::BranchTable { .. }) |
        Some(Operation::WasmState { .. }) | Some(Operation::WasmAccess { .. }) |
        Some(Operation::WasmVector { .. }) | Some(Operation::Prologue { .. }) |
        Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The destination, source and direction of a decoded Number increment or decrement into a register.
pub fn inc_dec_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, bool)> {
    match operation {
        Some(Operation::Number(NumberOperation::IncDec(
            crate::staged::numeric::IncDecOperation {
                destination,
                source,
                decrement,
                ..
            },
        ))) => Some((*destination, *source, *decrement)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) | Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The destination, operand and label range of a decoded int32 case index, where `operation` is one.
pub fn int_case_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, crate::bytecode::Operand, i32, i32)> {
    match operation {
        Some(Operation::Number(NumberOperation::IntCase(
            crate::staged::numeric::IntCaseOperation {
                destination,
                source,
                minimum,
                maximum,
                ..
            },
        ))) => Some((*destination, *source, *minimum, *maximum)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) | Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The comparison and operands of a decoded negated `CompareJump` (`JumpBinaryFalse`), where `operation` is one.
pub fn negated_comparison_jump<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(
    super::compare::Comparison,
    crate::bytecode::Operand,
    crate::bytecode::Operand,
)> {
    match operation {
        Some(Operation::CompareJump {
            comparison,
            left,
            right,
            negate: true,
        }) => Some((*comparison, *left, *right)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) | Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The checked access a decoded frame-environment local row makes: a read, unless `numeric_write` (a numeric
/// local's own write), and a store's write; any other row's `checked_local`.
pub fn environment_local_access(
    operation: Operation<(), ()>,
    numeric_write: bool,
) -> Option<super::CheckedLocal> {
    match operation {
        Operation::LoadEnvLocal { .. } if !numeric_write => Some(super::CheckedLocal::Read),
        Operation::StoreEnvLocal { initialize, .. } => Some(super::CheckedLocal::Write {
            initializing: initialize,
        }),
        operation => operation.checked_local(),
    }
}

/// The heap row a decoded operation takes, where the base region builds it from its own helper.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HeapRow {
    /// A capture read (`LoadCapture`).
    Capture,
    /// A capture store (`StoreCapture`).
    CaptureStore,
    /// A dense element read (`ElementRead`).
    ElementRead,
    /// A dense element store (`ElementWrite`).
    ElementWrite,
    /// The activation's `this` (`LoadThis`).
    This,
    /// A plain local load (`LoadLocalPlain`).
    LocalLoad,
    /// A plain local store that defines no register (`StoreLocalPlain`).
    LocalStore,
}

/// The heap row kind the decoded `operation` takes, where it is one.
pub fn heap_row_kind<W, P>(operation: Option<&Operation<W, P>>) -> Option<HeapRow> {
    match operation {
        Some(Operation::LoadCapture { .. }) => Some(HeapRow::Capture),
        Some(Operation::StoreCapture { .. }) => Some(HeapRow::CaptureStore),
        Some(Operation::ElementRead { .. }) => Some(HeapRow::ElementRead),
        Some(Operation::ElementWrite { .. }) => Some(HeapRow::ElementWrite),
        Some(Operation::LoadThis { .. }) => Some(HeapRow::This),
        Some(Operation::LoadLocalPlain { .. }) => Some(HeapRow::LocalLoad),
        Some(Operation::StoreLocalPlain { result: None, .. }) => Some(HeapRow::LocalStore),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::StoreLocalPlain { .. }) | Some(Operation::LoadLocalChecked { .. }) |
        Some(Operation::StoreLocalChecked { .. }) | Some(Operation::InitializeLocal { .. }) |
        Some(Operation::Jump { .. }) | Some(Operation::JumpIf { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofTest { .. }) |
        Some(Operation::TypeofString { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) | Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) | Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) | Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) | Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) | Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) | Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) | Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) | Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) | Some(Operation::Throw { .. }) |
        Some(Operation::ElementReadOperand { .. }) | Some(Operation::IncDecLocal { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The fast heap arm a decoded operation takes, where its kind names one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FastArm {
    /// A property key (`PropertyKey`).
    Key,
    /// One element appended to a literal array (`AppendArray` of one element).
    Append,
    /// A `for-in` step (`ForInNext`).
    ForIn,
    /// A `typeof` of a name index (`TypeofIndex`).
    TypeofIndex,
    /// An iterator result check (`RequireIteratorResult`).
    Object,
    /// A coercibility check (`RequireObjectCoercible`).
    Coercible,
    /// A unary operation (`Unary`).
    Unary,
    /// A `typeof` string or test (`TypeofString`, `TypeofTest`).
    TypeofWord,
}

/// The fast arm the decoded `operation` takes, where its kind names one.
pub fn fast_arm_kind<W, P>(operation: Option<&Operation<W, P>>) -> Option<FastArm> {
    match operation {
        Some(Operation::PropertyKey { .. }) => Some(FastArm::Key),
        Some(Operation::Protocol {
            step:
                Protocol::AppendArray {
                    length: 0,
                    spread: false,
                },
            operands: [_, Some(_)],
            ..
        }) => Some(FastArm::Append),
        Some(Operation::ForInNext { .. }) => Some(FastArm::ForIn),
        Some(Operation::TypeofIndex { .. }) => Some(FastArm::TypeofIndex),
        Some(Operation::RequireIteratorResult { .. }) => Some(FastArm::Object),
        Some(Operation::RequireObjectCoercible { .. }) => Some(FastArm::Coercible),
        Some(Operation::Unary { .. }) => Some(FastArm::Unary),
        Some(Operation::TypeofString { .. } | Operation::TypeofTest { .. }) => {
            Some(FastArm::TypeofWord)
        }
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::LogicalNot { .. }) | Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) | Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) | Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) | Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) | Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) | Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) | Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) | Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) | Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) | Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) | Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) | Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) | Some(Operation::LoadEnvLocal { .. }) |
        Some(Operation::StoreEnvLocal { .. }) | Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) | Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) | Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) | Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) | Some(Operation::Protocol { .. }) |
        Some(Operation::EnumeratedGet { .. }) | Some(Operation::FieldStoreMiss { .. }) |
        Some(Operation::IteratorCleanupPush { .. }) | Some(Operation::IteratorCleanupPop { .. }) |
        Some(Operation::StringCaseIndex { .. }) | Some(Operation::Suspend { .. }) |
        Some(Operation::Nop { .. }) | Some(Operation::GetField { .. }) |
        Some(Operation::SetField { .. }) | Some(Operation::StoreField { .. }) |
        Some(Operation::FieldGetHost { .. }) | Some(Operation::FieldAdd { .. }) |
        Some(Operation::Delete { .. }) | Some(Operation::IndexGetHost { .. }) |
        Some(Operation::Call { .. }) | Some(Operation::SpreadCall { .. }) |
        Some(Operation::SuperCall { .. }) | Some(Operation::Return { .. }) |
        Some(Operation::Throw { .. }) | Some(Operation::ElementRead { .. }) |
        Some(Operation::ElementReadOperand { .. }) | Some(Operation::IncDecLocal { .. }) |
        Some(Operation::ElementWrite { .. }) | Some(Operation::LoadCapture { .. }) |
        Some(Operation::StoreCapture { .. }) | Some(Operation::CompareJump { .. }) |
        Some(Operation::WasmFloat { .. }) | Some(Operation::WasmInt { .. }) |
        Some(Operation::WasmJump { .. }) | Some(Operation::BranchTable { .. }) |
        Some(Operation::WasmState { .. }) | Some(Operation::WasmAccess { .. }) |
        Some(Operation::WasmVector { .. }) | Some(Operation::Prologue { .. }) |
        Some(Operation::BodyEntry { .. }) => None,
    }
}
