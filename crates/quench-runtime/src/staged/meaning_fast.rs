//! Opcode meanings the dispatch tiers ask of a record, where no one decoded variant covers the
//! tier's test exactly. Each classification reads the record's decoded operation (`Operation::decode`,
//! the shared staged semantics) or a catalog trait, never the opcode's name.

use super::protocol_values::ValueStep;
use super::{Comparison, DecodeContext, Operation, Protocol};
use crate::bytecode::{Atom, FieldBase, FieldLookup, Operand, Register, WideInstruction};

/// The staged operation of `instruction`, with no constants or sites resolved (`Operation::decode`).
#[inline(always)]
fn decoded(instruction: WideInstruction) -> Option<Operation<(), ()>> {
    Operation::decode(instruction, DecodeContext::EMPTY)
}

/// The register an iterator result check reads (`RequireIteratorResult`, its second operand).
#[inline(always)]
pub fn require_iterator_result_operand(instruction: WideInstruction) -> Option<Register> {
    match decoded(instruction)? {
        // The record decodes to its own row; its protocol form names the register as its second operand.
        Operation::RequireIteratorResult { register } => Some(register),
        Operation::Protocol {
            step: Protocol::Value(ValueStep::RequireIteratorResult),
            operands,
            ..
        } => operands[1],
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::CountedLoop { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::LogicalNot { .. } |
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
        Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::ElementWrite { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => None,
    }
}

/// The feedback a site must hold before the direct run of an operation is admitted (`direct_feedback`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DirectFeedback {
    /// Admitted whatever the site has seen: a pure unary query decides from its operands.
    Unconditional,
    /// The site's operands are of a kind it has seen (not an unseen kind).
    OperandKinds,
    /// The element site has met a dense or typed element.
    Element,
    /// The field cache site (`u16`) is filled.
    FieldSite(u16),
}

/// The feedback the direct run of `operation` waits for at `instruction`, where the operation has a direct arm
/// (`Operation::direct_helper`); `None` for any other operation, and for a field read with no atom lookup.
pub fn direct_feedback<W, P>(
    operation: &Operation<W, P>,
    instruction: WideInstruction,
) -> Option<DirectFeedback> {
    match operation {
        Operation::Binary { .. } => Some(DirectFeedback::OperandKinds),
        Operation::ElementRead { .. } | Operation::ElementWrite { .. } => {
            Some(DirectFeedback::Element)
        }
        Operation::GetField {
            lookup: FieldLookup::Atom { cache_site, .. },
            ..
        } => Some(DirectFeedback::FieldSite(*cache_site)),
        Operation::GetField {
            lookup: FieldLookup::Site(_),
            ..
        } => None,
        Operation::SetField { .. } => {
            Some(DirectFeedback::FieldSite(instruction.cache_site_index()))
        }
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } => {
            Some(DirectFeedback::Unconditional)
        }
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::CountedLoop { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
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
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
        Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
        Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
        Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
        Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
        Operation::Protocol { .. } | Operation::ForInNext { .. } |
        Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
        Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
        Operation::StringCaseIndex { .. } | Operation::Suspend { .. } | Operation::Nop { .. } |
        Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
        Operation::FieldAdd { .. } | Operation::Delete { .. } | Operation::IndexGetHost { .. } |
        Operation::Call { .. } | Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
        Operation::Return { .. } | Operation::Throw { .. } |
        Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => None,
    }
}

/// The frame arms of a direct run (`run_direct`): each completes its operation in the running frame, or declines
/// (`false`) before any effect, where the general step decides. A tier implements the arms its frame can run.
pub trait DirectArms {
    /// The binary `operator` over `left` and `right`, written to the instruction's result or numeric local target.
    fn binary(&mut self, left: Operand, right: Operand, operator: u32) -> bool;
    /// The element `base[key]` read, written to the instruction's result.
    fn element_read(&mut self, base: Register, key: Operand) -> bool;
    /// The element store `base[key] = value`.
    fn element_write(&mut self, value: Register, base: Register, key: Register) -> bool;
    /// The named read `base.atom` through cache `cache_site`, written to the instruction's result.
    fn get_field(&mut self, atom: Atom, base: FieldBase, cache_site: u16) -> bool;
    /// The logical negation of `source`'s truthiness under `truth`, written to `destination`.
    fn logical_not(&mut self, destination: Register, source: Register, truth: super::TruthRule) -> bool;
    /// The `typeof` name index of `source`'s value, written to `destination`.
    fn typeof_index(&mut self, destination: Register, source: Register) -> bool;
}

/// Runs the frame arm of `operation` on `arms`: `true` where the arm completed it, `false` where it declines or
/// the operation has no direct arm.
pub fn run_direct<W, P>(operation: &Operation<W, P>, arms: &mut impl DirectArms) -> bool {
    match operation {
        Operation::Binary {
            left,
            right,
            operator,
            ..
        } => arms.binary(*left, *right, *operator),
        Operation::ElementRead { base, key, .. } => arms.element_read(*base, *key),
        Operation::ElementWrite {
            value, base, key, ..
        } => arms.element_write(*value, *base, *key),
        Operation::GetField {
            lookup:
                FieldLookup::Atom {
                    atom,
                    base,
                    cache_site,
                },
            ..
        } => arms.get_field(*atom, *base, *cache_site),
        Operation::GetField {
            lookup: FieldLookup::Site(_),
            ..
        } => false,
        Operation::LogicalNot {
            destination,
            source,
            truth,
        } => arms.logical_not(*destination, *source, *truth),
        Operation::TypeofIndex {
            destination,
            source,
        } => arms.typeof_index(*destination, *source),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::CountedLoop { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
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
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
        Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
        Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
        Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
        Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
        Operation::Protocol { .. } | Operation::ForInNext { .. } |
        Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
        Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
        Operation::StringCaseIndex { .. } | Operation::Suspend { .. } | Operation::Nop { .. } |
        Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. } |
        Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => false,
    }
}

/// The value register, receiver (`None` for `this`), atom and cache site of a decoded `SetField`, where
/// `operation` is one.
pub fn set_field_store<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Option<Register>, Atom, u16, bool)> {
    match operation {
        Some(Operation::SetField {
            value,
            base,
            atom,
            site,
            strict,
        }) => Some((*value, *base, *atom, *site, *strict)),
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) | Some(Operation::CountedLoop { .. }) |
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
        Some(Operation::GetField { .. }) | Some(Operation::StoreField { .. }) |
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

/// Whether the decoded `operation` is a comparison jump whose comparison is the one `operator` names (`Comparison::of_operator`).
pub fn is_compare_jump_of<W, P>(operation: Option<&Operation<W, P>>, operator: u32) -> bool {
    matches!(
        operation,
        Some(Operation::CompareJump { comparison, .. })
            if *comparison == Comparison::of_operator(operator)
    )
}

/// The comparison jump `operation` decodes to, its comparison and operands rewritten by `rewrite`; `None` for any
/// other operation. A caller is a row instance that fixes the comparison (a static fact of its record), so the
/// operation it steps is a `CompareJump` by its type: the step folds to that comparison alone instead of every
/// operation's arm (each lane comparison-jump instance held the whole operator step, ~40 KB), and a record that
/// decodes to anything else takes the general step.
pub fn compare_jump_with<W, P>(
    operation: Option<Operation<W, P>>,
    rewrite: impl FnOnce(Comparison, Operand, Operand) -> (Comparison, Operand, Operand),
) -> Option<Operation<W, P>> {
    match operation {
        Some(Operation::CompareJump {
            comparison,
            left,
            right,
            negate,
        }) => {
            let (comparison, left, right) = rewrite(comparison, left, right);
            Some(Operation::CompareJump {
                comparison,
                left,
                right,
                negate,
            })
        }
        None | Some(Operation::Move { .. }) | Some(Operation::LoadConst { .. }) |
        Some(Operation::LoadLocalPlain { .. }) | Some(Operation::StoreLocalPlain { .. }) |
        Some(Operation::LoadLocalChecked { .. }) | Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::InitializeLocal { .. }) | Some(Operation::Jump { .. }) | Some(Operation::CountedLoop { .. }) |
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

/// The element access a decoded operation makes: a read of `base[key]` into `destination`, or a store of `value`.
pub enum ElementAccess {
    /// `destination` takes `base[key]`.
    Read {
        base: Register,
        key: Operand,
        destination: Register,
    },
    /// `base[key]` takes `value`.
    Write {
        value: Register,
        base: Register,
        key: Register,
        strict: bool,
    },
}

/// The element access `operation` makes, where it is an element read or write (`ElementRead`, `ElementWrite`).
pub fn element_access<W, P>(operation: Operation<W, P>) -> Option<ElementAccess> {
    match operation {
        Operation::ElementRead {
            base,
            key,
            destination,
        } => Some(ElementAccess::Read {
            base,
            key,
            destination,
        }),
        Operation::ElementWrite {
            value,
            base,
            key,
            strict,
        } => Some(ElementAccess::Write {
            value,
            base,
            key,
            strict,
        }),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::CountedLoop { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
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
        Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => None,
    }
}
