//! The staged operation an instruction denotes: the `Operation` enum, its decode by the catalog
//! decoder for the opcode (`Op::staged`), and its queries over instructions. `staged.rs` re-exports it.

#[cfg(not(stencil_build))]
use super::wasm_jump::WasmJump;
use super::*;

#[cfg(not(stencil_build))]
#[path = "operation/variants.rs"]
mod variants;
#[cfg(stencil_build)]
mod variants {
    include!(concat!(env!("OUT_DIR"), "/operation_kinds.rs"));
}
pub use variants::Operation;

/// The 73 variants that are neither in `plain_operation_arms!` nor in `operation_extra_arms!`. Each match that uses
/// these lists names its own remaining variants beside them, so a new variant fails to compile in each match until
/// it is placed.
macro_rules! operation_core_arms {
    () => {
        Operation::LoadConst { .. } | Operation::StoreLocalPlain { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::CountedLoop(_) |
        Operation::LoadThis { .. } | Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::TypeofTest { .. } |
        Operation::TypeofString { .. } | Operation::IndexWrite { .. } | Operation::AddSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::Void { .. } | Operation::Unary { .. } |
        Operation::PropertyKey { .. } | Operation::Equality { .. } |
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
        Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
        Operation::CloneEnv { .. } | Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } | Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } | Operation::Protocol { .. } |
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. } |
        Operation::FieldStoreMiss { .. } | Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } | Operation::StringCaseIndex { .. } |
        Operation::Suspend { .. } | Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
        Operation::FieldAdd { .. } | Operation::Delete { .. } | Operation::IndexGetHost { .. } |
        Operation::Call { .. } | Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
        Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::LoadCapture { .. } |
        Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
        Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. }
    };
}

/// The 77 variants that the dispatch matches leave to their fallback arm: `operation_core_arms!` and the four
/// register and local reads (`Nop`, `Move`, and the plain and checked local loads).
macro_rules! plain_operation_arms {
    () => {
        operation_core_arms!() | Operation::Move { .. } | Operation::LoadLocalPlain { .. } |
        Operation::LoadLocalChecked { .. } | Operation::Nop { .. }
    };
}

/// The fourteen variants `plain_operation_arms!` does not name.
macro_rules! operation_extra_arms {
    () => {
        Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
        Operation::TypeofIndex { .. } | Operation::LoadName { .. } | Operation::Binary { .. } |
        Operation::GlobalTypeof { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
        Operation::ElementRead { .. } | Operation::ElementWrite { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. }
    };
}

/// Every `Operation` variant as one or-pattern: the fallback arm of each decision on an operation. Explicit arms
/// come first and the fallback names every variant, so a new variant fails to compile at each decision until it
/// is routed there.
macro_rules! operation_variants {
    () => {
        plain_operation_arms!() | operation_extra_arms!()
    };
}

/// Each `Operation` variant as a number, for the dispatchers' compile-time choice of arm (`step_of` and the other
/// `*_of` steps): a caller that knows its variant passes it, and every other arm is dropped before code generation
/// (an `if const` test); `ANY` runs every arm, as the interpreter does.
#[path = "operation/kind.rs"]
pub mod kind;

/// Decoding reads instructions and the opcode catalog, which the stencil build (`quench-bjit`) does
/// not have: a stencil row builds its operation from its holes instead.
#[cfg(not(stencil_build))]
#[path = "operation/decoding.rs"]
mod decoding;

#[cfg(not(stencil_build))]
#[path = "operation/field_decoding.rs"]
mod field_decoding;

#[cfg(not(stencil_build))]
#[path = "operation/value_decoding.rs"]
mod value_decoding;

/// A checked access of a local binding as its staged row makes it (`Operation::checked_local`): the
/// steps of `LoadLocalChecked`, `StoreLocalChecked` and `InitializeLocal` a tier's fast row over the
/// slot follows, with the row's own miss (the deleted marker) leaving to the interpreter's step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CheckedLocal {
    /// The read of an initialized binding: a slot holding the deleted marker misses (`read_initialized_local`).
    Read,
    /// The write of the first operand: a declaration's own store (`initializing`) whatever the slot holds,
    /// else only over an initialized binding (`write_initialized_local`).
    Write { initializing: bool },
    /// The opening of the binding's temporal dead zone: the deleted marker written.
    Open,
}

#[path = "operation/rewrites.rs"]
mod rewrites;

// The instruction queries the tiers ask: see `queries`.
#[cfg(not(stencil_build))]
#[path = "operation/queries.rs"]
mod queries;

/// The most cache sites one instruction names: a nested lookup's first and second reads and its sink.
#[cfg(not(stencil_build))]
const MAX_FIELD_CACHE_SITES: usize = 3;
/// The field cache sites of one instruction, each with whether it is read (`true`) or stored through.
#[cfg(not(stencil_build))]
pub type FieldCacheSites = smallvec::SmallVec<[(u16, bool); MAX_FIELD_CACHE_SITES]>;
