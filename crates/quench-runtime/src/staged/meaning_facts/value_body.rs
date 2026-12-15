//! The straight-line value body steps a body-shape proof follows (`vm::wasm_js::copy_shape`): the register,
//! frame and field reads, a number addition, a call site and a return, each as the variant the staged rows read.

use crate::bytecode::Atom;
use super::super::{CallOperation, Invocation, NumberOperation, Operation};
use crate::bytecode::{FieldLookup, Register};
use crate::staged::numeric::ArithmeticOperation;
use crate::vm::operations::NumberArithmetic;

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
    Call(Invocation),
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
        Operation::Call(CallOperation::Site(call)) => ValueStep::Call(call),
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
        Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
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
        Operation::Suspend { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
        Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
        Operation::FieldAdd { .. } | Operation::Delete { .. } | Operation::IndexGetHost { .. } |
        Operation::Call { .. } | Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
        Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
        Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
        Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
        Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
        Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
        Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => ValueStep::Other,
    }
}
