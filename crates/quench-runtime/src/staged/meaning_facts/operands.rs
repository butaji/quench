//! The operands of a decoded record, where it is the operation a fact names: tiers read a record's
//! registers, constants and lookups here, once, from the staged decode, never from its raw fields.

use crate::bytecode::{FieldLookup, Operand, Register, Traits, WideInstruction};
use crate::staged::meaning::{Meaning, means, performed};
use crate::staged::numeric::{
    ArithmeticMode, ArithmeticOperation, BitwiseOperation, IncDecOperation, IntCaseOperation,
    RemainderOperation, ToNumericOperation,
};
use crate::staged::protocol_classes::ClassStep;
use crate::staged::{Comparison, NumberOperation, Operation, Protocol};
use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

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
        Some(Operation::WasmFloat { .. }) | Some(Operation::WasmInt { .. }) |
        Some(Operation::WasmJump { .. }) | Some(Operation::BranchTable { .. }) |
        Some(Operation::WasmState { .. }) | Some(Operation::WasmAccess { .. }) |
        Some(Operation::WasmVector { .. }) | Some(Operation::Prologue { .. }) |
        Some(Operation::BodyEntry { .. }) => None,
    }
}

/// The Number relation a comparison jump's operator names (`==` included) and its operands, where `instruction` is one.
pub fn compared_relation_operands(
    instruction: WideInstruction,
) -> Option<(NumberRelation, Operand, Operand)> {
    let (_, left, right) =
        compared_operands(crate::staged::meaning::performed(instruction).as_ref())?;
    let relation = NumberRelation::from_operator(instruction.binary_operator_field())?;
    Some((relation, left, right))
}

/// The case slot a dense switch's `IntCase` writes, where `operation` is one.
pub fn int_case_destination<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::IntCase(IntCaseOperation {
            destination, ..
        }))) => Some(*destination),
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

/// The register a Number conversion to a numeric value reads (`ToNumeric`), where `operation` is one.
pub fn to_numeric_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Number(NumberOperation::ToNumeric(ToNumericOperation {
            source, ..
        }))) => Some(*source),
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
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) | Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) | Some(Operation::TypeofString { .. }) |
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
            mode: ArithmeticMode::Canonical,
        }))) => Some((*operation, *destination, *left, *right)),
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

/// The register an iterator result check reads (`RequireIteratorResult`), where `operation` is one.
pub fn iterator_result_checked<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::RequireIteratorResult { register }) => Some(*register),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) | Some(Operation::LogicalNot { .. }) |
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

/// The iterator a loop's cleanup entry holds (`IteratorCleanupPush`), where `operation` is one.
pub fn iterator_cleanup_pushed<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::IteratorCleanupPush { iterator, .. }) => Some(*iterator),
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
        Some(Operation::FieldStoreMiss { .. }) | Some(Operation::IteratorCleanupPop { .. }) |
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

/// The register an `await` reads its value from, where `operation` is one.
pub fn awaited_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Suspend {
            kind: crate::staged::Suspension::Await,
            value,
            ..
        }) => Some(*value),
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

/// The value and destination registers of a decoded plain `yield` (`Suspension::Yield`), where `operation` is one.
pub fn yield_parts<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, Register)> {
    match operation {
        Some(Operation::Suspend {
            kind: crate::staged::Suspension::Yield { .. },
            value,
            destination,
        }) => Some((*value, *destination)),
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

/// The register a decoded `Return` returns, where `operation` is one.
pub fn returned_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Return { source }) => Some(*source),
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

/// The constant-pool index a `LoadConst` record loads, where `instruction` is one: decoding it
/// needs the tier's pool (`Operation::LoadConst`), so an analysis without one reads the index.
pub fn loaded_constant_index(instruction: WideInstruction) -> Option<usize> {
    means(instruction, Meaning::LoadConst).then(|| instruction.constant_index())
}

/// The register an `arguments[i]` read takes its index from (`ArgumentGet`), where `operation` is one.
pub fn argument_index<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::ArgumentGet { index, .. }) => Some(*index),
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

/// The destination and local slot of a checked local read (`LoadLocalChecked`), where `operation` is one.
pub fn loaded_local_slot<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    match operation {
        Some(Operation::LoadLocalChecked {
            destination, slot, ..
        }) => Some((*destination, *slot)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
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

/// The operator and the two operand registers of a binary operator record (`Binary`), where `instruction` is one.
pub fn binary_operator_operands(instruction: WideInstruction) -> Option<(u32, Operand, Operand)> {
    means(instruction, Meaning::Binary).then(|| {
        (
            instruction.binary_operator(),
            instruction.operand_b(),
            instruction.operand_c(),
        )
    })
}

/// The atom and cache site of a by-name global read (`LoadName`, `LoadNameCall`), where `instruction` is one.
pub fn loaded_name_site(instruction: WideInstruction) -> Option<(u32, u16)> {
    match Operation::<(), ()>::decode_load_name(instruction, ())? {
        Operation::LoadName { atom, site, .. } => Some((atom, site)),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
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

/// The lookup and destination register a decoded `GetField` reads a named field with, where `operation` is one.
pub fn read_field_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(FieldLookup, Register)> {
    match operation {
        Some(Operation::GetField {
            lookup,
            destination,
            ..
        }) => Some((*lookup, *destination)),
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

/// The record a `Jump` continues at, where `instruction` is one.
pub fn jump_destination(instruction: WideInstruction) -> Option<usize> {
    jump_target_of(instruction, Meaning::Jump)
}

/// The record a comparison jump (`CompareJump`) takes its jump to, where `instruction` is one.
pub fn compare_jump_target(instruction: WideInstruction) -> Option<usize> {
    jump_target_of(instruction, Meaning::CompareJump)
}

/// The register a decoded increment or decrement reads (`IncDec`, into a register or a numeric
/// local), where `operation` is one.
pub fn inc_dec_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(
            Operation::Number(NumberOperation::IncDec(IncDecOperation { source, .. }))
            | Operation::IncDecLocal { source, .. },
        ) => Some(*source),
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
        Some(Operation::ElementWrite { .. }) | Some(Operation::LoadCapture { .. }) |
        Some(Operation::StoreCapture { .. }) | Some(Operation::CompareJump { .. }) |
        Some(Operation::WasmFloat { .. }) | Some(Operation::WasmInt { .. }) |
        Some(Operation::WasmJump { .. }) | Some(Operation::BranchTable { .. }) |
        Some(Operation::WasmState { .. }) | Some(Operation::WasmAccess { .. }) |
        Some(Operation::WasmVector { .. }) | Some(Operation::Prologue { .. }) |
        Some(Operation::BodyEntry { .. }) => None,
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
        Some(Operation::ForInNext { .. }) | Some(Operation::FieldStoreMiss { .. }) |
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
        None | Some(Operation::LoadConst { .. }) | Some(Operation::LoadLocalPlain { .. }) |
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

/// The register a truth jump (`JumpTrue`, `JumpFalse`) tests, where `operation` is one.
pub fn jump_tested_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::JumpIf { register, .. }) => Some(*register),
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

/// The base and key operands of an element read (`ElementRead`, `ElementReadOperand`).
pub fn element_read_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Operand, Operand)> {
    match operation {
        Some(Operation::ElementRead { base, key, .. }) => Some((Operand::register(*base), *key)),
        Some(Operation::ElementReadOperand { base, key, .. }) => Some((*base, *key)),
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
        Some(Operation::IncDecLocal { .. }) | Some(Operation::ElementWrite { .. }) |
        Some(Operation::LoadCapture { .. }) | Some(Operation::StoreCapture { .. }) |
        Some(Operation::CompareJump { .. }) | Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) | Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) | Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) | Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) | Some(Operation::BodyEntry { .. }) => None,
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

/// The register a `GetAsyncIterator` reads its value from, where `operation` is one.
pub fn async_iterable_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Protocol {
            step: Protocol::Value(crate::staged::protocol_values::ValueStep::GetAsyncIterator),
            operands: [_, source],
            ..
        }) => *source,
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

fn jump_target_of(instruction: WideInstruction, meaning: Meaning) -> Option<usize> {
    means(instruction, meaning).then(|| instruction.jump_target() as usize)
}

/// The register and slot a plain local load reads (`LoadLocalPlain`), where `operation` is one.
pub fn loaded_plain_local<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    match operation {
        Some(Operation::LoadLocalPlain { destination, slot }) => Some((*destination, *slot)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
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

/// The source register and slot of a plain local store defining no register (`StoreLocalPlain`), where
/// `operation` is one.
pub fn stored_plain_local<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    match operation {
        Some(Operation::StoreLocalPlain {
            source,
            slot,
            result: None,
        }) => Some((*source, *slot)),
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

/// The register a decoded `RequireObjectCoercible` checks, where `operation` is one.
pub fn coerced_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::RequireObjectCoercible { register }) => Some(*register),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) |
        Some(Operation::JumpIf { .. }) | Some(Operation::LoadThis { .. }) |
        Some(Operation::LoadCallee { .. }) | Some(Operation::Number { .. }) |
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

/// The record a `ForInNext` continues at once no key is left, where `instruction` is one.
pub fn for_in_exit_target(instruction: WideInstruction) -> Option<usize> {
    matches!(performed(instruction), Some(Operation::ForInNext { .. }))
        .then(|| instruction.jump_target() as usize)
}
