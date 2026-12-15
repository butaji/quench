//! The routes of the name, environment and iteration rows. `route` is the one exhaustive classification of an
//! operation: the route its row takes. Each route's function runs its own rows; an operation no route names
//! (`Route::Other`) is unresolved, unless the spread or capture dispatcher admits it.

use super::super::{NumericFrame, NumericStage, Operation, Step, op_kind};
use super::globals::{
    global_lexical_load, global_lexical_store, global_typeof, global_write, load_name, set_function_name,
};
use super::locals::{
    argument_get, arguments_length, by_host, enumerated_get, for_in_next, iterator_cleanup_pop,
    iterator_cleanup_push, load_environment, store_environment,
};
use super::{CaptureKinds_, LocalStep, Protocol, RoutedKinds_, SpreadKinds_};
use crate::staged::ArenaStage;
use crate::staged::op_kind::KindGroup;
use crate::staged::CallKind;

/// Leave the row `Unresolved` unless a dispatcher for `$KIND` admits the kind group `$group` (`op_kind::admits`).
/// The test is a constant, so an admitted row compiles to its body alone.
macro_rules! admit {
    ($KIND:ident, $group:ty) => {
        if const { !op_kind::admits::<$KIND, $group>() } {
            return Step::Unresolved;
        }
    };
}

/// The route an operation takes through the name, environment and iteration rows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Environment,
    Global,
    Lexical,
    Protocol,
    Iteration,
    Cleanup,
    Spread,
    Capture,
    Other,
}

/// The rows of each route, one macro per route: `route` classifies by them, and each route's step function
/// names every other route's rows as its unreachable complement, so each match covers every variant without a
/// wildcard arm. A variant added to `Operation` must be listed in one of these or in `other_rows!`.
macro_rules! environment_rows {
    () => {
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } | Operation::ArgumentsLength { .. } |
        Operation::ArgumentGet { .. }
    };
}
macro_rules! global_rows {
    () => {
        Operation::GlobalTypeof { .. } | Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. }
    };
}
macro_rules! lexical_rows {
    () => {
        Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } | Operation::LoadName { .. }
    };
}
macro_rules! protocol_rows {
    () => {
        Operation::Protocol { .. } | Operation::CloneEnv { .. }
    };
}
macro_rules! iteration_rows {
    () => {
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. }
    };
}
macro_rules! cleanup_rows {
    () => {
        Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. }
    };
}
macro_rules! spread_rows {
    () => {
        Operation::SpreadCall { .. } | Operation::SuperCall { .. }
    };
}
macro_rules! capture_rows {
    () => {
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. }
    };
}

/// Every `Operation` variant that no route above names: `route` sends them to `Route::Other`.
macro_rules! other_rows {
    () => {
         Operation::AddSite { .. } | Operation::Allocate { .. } | Operation::ArrayAppend { .. } |
         Operation::ArrayLength { .. } | Operation::BackEdge { .. } | Operation::Binary { .. } |
         Operation::BodyEntry { .. } | Operation::BranchTable { .. } | Operation::Call { .. } |
         Operation::CompareJump { .. } | Operation::CountedLoop { .. } |
         Operation::DefineElement { .. } | Operation::Delete { .. } |
         Operation::DirectArray { .. } | Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
         Operation::ElementWrite { .. } | Operation::Equality { .. } | Operation::FieldAdd { .. } |
         Operation::FieldGetHost { .. } | Operation::FieldStoreMiss { .. } | Operation::GetField { .. } |
         Operation::GuardDeclared { .. } | Operation::GuardIdentity { .. } | Operation::GuardPrototype { .. } |
         Operation::GuardRealm { .. } | Operation::GuardShape { .. } | Operation::GuardStores { .. } |
         Operation::IncDecLocal { .. } | Operation::IndexGetHost { .. } | Operation::IndexSetHelper { .. } |
         Operation::IndexWrite { .. } | Operation::InitializeLocal { .. } | Operation::InstanceOf { .. } |
         Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadCallee { .. } |
         Operation::LoadConst { .. } | Operation::LoadLocalChecked { .. } | Operation::LoadLocalPlain { .. } |
         Operation::LoadThis { .. } | Operation::LogicalNot { .. } | Operation::Move { .. } |
         Operation::NamingSite { .. } | Operation::Nop { .. } | Operation::Number { .. } |
         Operation::Prologue { .. } | Operation::PropertyKey { .. } | Operation::RequireIteratorResult { .. } |
         Operation::RequireObjectCoercible { .. } | Operation::Return { .. } | Operation::Safepoint { .. } |
         Operation::SetField { .. } | Operation::StoreField { .. } | Operation::StoreLocalChecked { .. } |
         Operation::StoreLocalPlain { .. } | Operation::StringCaseIndex { .. } |
         Operation::SuperConstArrayObject2 { .. } | Operation::Suspend { .. } | Operation::Throw { .. } |
         Operation::TypedLength { .. } | Operation::TypeofIndex { .. } | Operation::TypeofString { .. } |
         Operation::TypeofTest { .. } | Operation::Unary { .. } | Operation::Void { .. } |
         Operation::WasmAccess { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
         Operation::WasmJump { .. } | Operation::WasmState { .. } | Operation::WasmVector { .. }
    };
}

/// The route of `operation`: each route's rows, and the rest in `other_rows!`.
#[inline(always)]
fn route<W, P>(operation: &Operation<W, P>) -> Route {
    match *operation {
        environment_rows!() => Route::Environment,
        global_rows!() => Route::Global,
        lexical_rows!() => Route::Lexical,
        protocol_rows!() => Route::Protocol,
        iteration_rows!() => Route::Iteration,
        cleanup_rows!() => Route::Cleanup,
        spread_rows!() => Route::Spread,
        capture_rows!() => Route::Capture,
        other_rows!() => Route::Other,
    }
}

/// Run a name, environment or iteration `operation` on `frame`; `Unresolved` where the frame has neither the
/// row's own reading nor a host for its callout.
#[inline(always)]
pub(in crate::staged) fn step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match route(&operation) {
        Route::Environment => environment_step::<KIND, S, F>(stage, frame, operation),
        Route::Global => global_step::<KIND, S, F>(stage, frame, operation),
        Route::Lexical => lexical_step::<KIND, S, F>(stage, frame, operation),
        Route::Protocol => protocol_step::<KIND, S, F>(stage, frame, operation),
        Route::Iteration => iteration_step::<KIND, S, F>(stage, frame, operation),
        Route::Cleanup => cleanup_step::<KIND, S, F>(stage, frame, operation),
        Route::Spread => spread_step::<KIND, S, F>(stage, frame, operation),
        Route::Capture => capture_step::<KIND, S, F>(stage, frame, operation),
        Route::Other => unrouted::<KIND, S, F>(),
    }
}

/// The environment-local reads and writes and the arguments reads.
#[inline(always)]
fn environment_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LoadEnvLocal { destination, slot } => {
            admit!(KIND, op_kind::kind_types::LoadEnvLocal_);
            load_environment(stage, frame, destination, slot)
        }
        Operation::StoreEnvLocal { source, slot, result, initialize } => {
            admit!(KIND, op_kind::kind_types::StoreEnvLocal_);
            store_environment(stage, frame, (source, slot, initialize), result)
        }
        Operation::ArgumentsLength { destination, slot } => {
            admit!(KIND, op_kind::kind_types::ArgumentsLength_);
            arguments_length(stage, frame, destination, slot)
        }
        Operation::ArgumentGet { destination, index, slot } => {
            admit!(KIND, op_kind::kind_types::ArgumentGet_);
            argument_get(stage, frame, destination, index, slot)
        }
        global_rows!() | lexical_rows!() | protocol_rows!() | iteration_rows!() | cleanup_rows!() |
        spread_rows!() | capture_rows!() | other_rows!() => unreachable!("`route` sends only the environment rows here"),
    }
}

/// The global-name writes and reads of `typeof`, and of the function naming.
#[inline(always)]
fn global_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::GlobalTypeof { destination, atom, site } => {
            admit!(KIND, op_kind::kind_types::GlobalTypeof_);
            global_typeof(stage, frame, destination, (atom, site))
        }
        Operation::SetFunctionName { function, name, site } => {
            admit!(KIND, op_kind::kind_types::SetFunctionName_);
            set_function_name(stage, frame, function, (name, site))
        }
        Operation::GlobalWrite { source, atom, site, initialize } => {
            admit!(KIND, op_kind::kind_types::GlobalWrite_);
            global_write(stage, frame, source, (atom, site, initialize))
        }
        environment_rows!() | lexical_rows!() | protocol_rows!() | iteration_rows!() | cleanup_rows!() |
        spread_rows!() | capture_rows!() | other_rows!() => unreachable!("`route` sends only the global-name rows here"),
    }
}

/// The script-top-level lexical accesses and the global-name read.
#[inline(always)]
fn lexical_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::GlobalLexicalLoad { destination, declaration, site } => {
            admit!(KIND, op_kind::kind_types::GlobalLexicalLoad_);
            global_lexical_load(stage, frame, destination, (declaration, site))
        }
        Operation::GlobalLexicalStore { source, declaration, site, initialize } => {
            admit!(KIND, op_kind::kind_types::GlobalLexicalStore_);
            global_lexical_store(stage, frame, source, (declaration, site, initialize))
        }
        Operation::LoadName { destination, atom, site, receiver, proof } => {
            admit!(KIND, op_kind::kind_types::LoadName_);
            load_name(stage, frame, (destination, receiver), (atom, site), proof)
        }
        environment_rows!() | global_rows!() | protocol_rows!() | iteration_rows!() | cleanup_rows!() |
        spread_rows!() | capture_rows!() | other_rows!() => unreachable!("`route` sends only the lexical rows here"),
    }
}

/// The protocol steps and the callouts that name no register of their own.
#[inline(always)]
fn protocol_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        // A frame's in-place rest read answers the value, which the row defines as every other
        // names row defines its own (`row_writes_result` holds for `RestLength` and `RestGet`).
        Operation::Protocol {
            step: Protocol::RestView { get, fixed, .. },
            destination: Some(destination),
            operands,
        } if let Some((value, fact)) = {
            stage.heap_read();
            frame.rest_view(stage, get, fixed, operands[0])
        } => {
            admit!(KIND, op_kind::kind_types::Protocol_);
            frame.write(stage, destination, value, fact);
            Step::Value(value)
        }
        Operation::Protocol { step, destination, operands } => {
            admit!(KIND, op_kind::kind_types::Protocol_);
            stage.heap_read();
            stage.call(CallKind::Guest);
            let answer = frame.protocol(stage, step, operands);
            super::super::callout::defining(stage, frame, answer, destination)
        }
        Operation::CloneEnv { plan } => {
            admit!(KIND, op_kind::kind_types::CloneEnv_);
            by_host(stage, frame, LocalStep::Clone { plan }, (None, None))
        }
        environment_rows!() | global_rows!() | lexical_rows!() | iteration_rows!() | cleanup_rows!() |
        spread_rows!() | capture_rows!() | other_rows!() => unreachable!("`route` sends only the protocol rows here"),
    }
}

/// The for-in and enumeration steps.
#[inline(always)]
fn iteration_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::ForInNext { destination, state } => {
            admit!(KIND, op_kind::kind_types::ForInNext_);
            for_in_next(stage, frame, destination, state)
        }
        Operation::EnumeratedGet { destination, state, base, key } => {
            admit!(KIND, op_kind::kind_types::EnumeratedGet_);
            enumerated_get(stage, frame, destination, [state, base, key])
        }
        environment_rows!() | global_rows!() | lexical_rows!() | protocol_rows!() | cleanup_rows!() |
        spread_rows!() | capture_rows!() | other_rows!() => unreachable!("`route` sends only the iteration rows here"),
    }
}

/// The iterator cleanup stack.
#[inline(always)]
fn cleanup_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::IteratorCleanupPush { iterator, done } => {
            admit!(KIND, op_kind::kind_types::IteratorCleanupPush_);
            iterator_cleanup_push(stage, frame, iterator, done)
        }
        Operation::IteratorCleanupPop { .. } => {
            admit!(KIND, op_kind::kind_types::IteratorCleanupPop_);
            iterator_cleanup_pop(stage, frame)
        }
        environment_rows!() | global_rows!() | lexical_rows!() | protocol_rows!() | iteration_rows!() |
        spread_rows!() | capture_rows!() | other_rows!() => unreachable!("`route` sends only the cleanup rows here"),
    }
}

/// The spread and super calls, which have a module of their own. Only a dispatcher that admits them, and
/// that no name route claims, reaches it.
#[inline(always)]
fn spread_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if const { op_kind::outside::<KIND, RoutedKinds_>() && op_kind::admits::<KIND, SpreadKinds_>() } {
        super::super::spread::step_of::<KIND, _, _>(stage, frame, operation)
    } else {
        unreachable!()
    }
}

/// The captures, which have a module of their own. Only a dispatcher that admits them, and that no name route
/// claims, reaches it.
#[inline(always)]
fn capture_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if const { op_kind::outside::<KIND, RoutedKinds_>() && op_kind::admits::<KIND, CaptureKinds_>() } {
        super::super::captures::step_of::<KIND, _, _>(stage, frame, operation)
    } else {
        unreachable!()
    }
}

/// An operation no name route claims: unresolved, for a dispatcher that admits none of the routed or delegated
/// kinds.
#[inline(always)]
fn unrouted<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>() -> Step<S::Word, F::Control> {
    if const {
        op_kind::outside::<KIND, RoutedKinds_>()
            && op_kind::outside::<KIND, SpreadKinds_>()
            && op_kind::outside::<KIND, CaptureKinds_>()
    } {
        Step::Unresolved
    } else {
        unreachable!()
    }
}
