//! The dispatch of `step`: each `step_of` link runs the arms of one group of operations and hands the
//! rest to the next link, so each arm keeps its own `KIND` admission in a function of its own.
use crate::staged::op_kind::{KindGroup, kind_group};
use core::ops::ControlFlow;
use super::calls::call_step_of;
use super::guards::guard_step_of;
use super::locals::inc_dec_local;
use super::registers::{RegisterKinds_, register_step_of};
use super::property::PropertyKinds_;
use super::values::value_step_of;
use super::*;
use crate::staged::{Sloppy, Strict};

// The kinds of the keyed operations (`keyed_step_of`).
kind_group!(KeyedKinds_ = super::op_kind::kind_types::Delete_, super::op_kind::kind_types::ElementRead_, super::op_kind::kind_types::ElementReadOperand_, super::op_kind::kind_types::ElementWrite_);

// The kinds of the generic operations (`generic::step_of`).
kind_group!(GenericKinds_ = super::op_kind::kind_types::Void_, super::op_kind::kind_types::Unary_, super::op_kind::kind_types::PropertyKey_, super::op_kind::kind_types::Equality_, super::op_kind::kind_types::Binary_, super::op_kind::kind_types::CompareJump_);

// The kinds of the call and return operations (`call_step_of`).
kind_group!(CallKinds_ = super::op_kind::kind_types::Call_, super::op_kind::kind_types::Return_);

// The kinds of the name operations (`names::step_of`).
kind_group!(NamesKinds_ = super::op_kind::kind_types::LoadEnvLocal_, super::op_kind::kind_types::StoreEnvLocal_, super::op_kind::kind_types::ArgumentsLength_, super::op_kind::kind_types::ArgumentGet_, super::op_kind::kind_types::GlobalTypeof_, super::op_kind::kind_types::GlobalWrite_, super::op_kind::kind_types::GlobalLexicalLoad_, super::op_kind::kind_types::GlobalLexicalStore_, super::op_kind::kind_types::LoadName_, super::op_kind::kind_types::Protocol_, super::op_kind::kind_types::ForInNext_, super::op_kind::kind_types::EnumeratedGet_, super::op_kind::kind_types::SpreadCall_, super::op_kind::kind_types::SuperCall_, super::op_kind::kind_types::LoadCapture_, super::op_kind::kind_types::StoreCapture_, super::op_kind::kind_types::CloneEnv_, super::op_kind::kind_types::IteratorCleanupPush_, super::op_kind::kind_types::IteratorCleanupPop_, super::op_kind::kind_types::SetFunctionName_);

// The kinds of the tier guards and the back edge (`guard_step_of`).
kind_group!(GuardKinds_ = super::op_kind::kind_types::GuardIdentity_, super::op_kind::kind_types::GuardRealm_, super::op_kind::kind_types::GuardDeclared_, super::op_kind::kind_types::GuardPrototype_, super::op_kind::kind_types::GuardShape_, super::op_kind::kind_types::GuardStores_, super::op_kind::kind_types::BackEdge_);

// Every group of kinds `step_of` routes above its value tail: the value tail runs only the others.
kind_group!(RoutedGroups_ = super::op_kind::kind_types::Jump_, super::op_kind::kind_types::CountedLoop_, super::op_kind::kind_types::JumpIf_, super::op_kind::kind_types::Throw_, super::op_kind::kind_types::Number_, super::op_kind::kind_types::IncDecLocal_, PropertyKinds_, KeyedKinds_, GenericKinds_, CallKinds_, RegisterKinds_, NamesKinds_, GuardKinds_);

/// Run `operation` on `frame`; its word or where control goes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match control_step::<KIND, _, _>(stage, frame, operation) {
        ControlFlow::Break(step) => step,
        ControlFlow::Continue(rest) => step_of_numeric::<KIND, _, _>(stage, frame, rest),
    }
}

/// Both flow projections take the same control edges. Only their remaining rows differ.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn control_step<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> ControlFlow<Step<S::Word, F::Control>, Operation<S::Word, S::Proof>> {
    ControlFlow::Break(match operation {
        Operation::Jump => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Jump_,
            Step::Control(frame.jump(stage))
        ),
        Operation::CountedLoop(edge) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::CountedLoop_,
            super::counted_loop::step(stage, frame, edge)
        ),
        Operation::JumpIf {
            register,
            taken,
            truth,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::JumpIf_,
            jump_if(stage, frame, register, taken, truth)
        ),
        Operation::Throw { source } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Throw_,
            raise_step(stage, frame, source)
        ),
        rest => return ControlFlow::Continue(rest),
    })
}

/// The Number and local-increment arms of `step_of`, after its control arms.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_numeric<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Number(operation) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Number_,
            numeric::step(stage, frame, operation)
        ),
        Operation::IncDecLocal {
            local,
            source,
            decrement,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::IncDecLocal_,
            inc_dec_local(stage, frame, local, source, decrement)
        ),
        rest => step_of_properties::<KIND, _, _>(stage, frame, rest),
    }
}

/// The named property and keyed arms of `step_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_properties<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        property @ (Operation::GetField { .. }
        | Operation::SetField { .. }
        | Operation::StoreField { .. }
        | Operation::FieldGetHost { .. }
        | Operation::FieldAdd { .. }
        | Operation::IndexGetHost { .. }) => admitted_arm!(
            KIND,
            PropertyKinds_,
            super::property::property_step_of::<KIND, _, _>(stage, frame, property)
        ),
        keyed @ (Operation::Delete { .. }
        | Operation::ElementRead { .. }
        | Operation::ElementReadOperand { .. }
        | Operation::ElementWrite { .. }) => admitted_arm!(
            KIND,
            KeyedKinds_,
            keyed_step_of::<KIND, _, _>(stage, frame, keyed)
        ),
        rest => step_of_generic::<KIND, _, _>(stage, frame, rest),
    }
}

/// The generic arm of `step_of`: comparisons, binaries, unaries and `void`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_generic<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        generic @ (Operation::Void { .. }
        | Operation::Unary { .. }
        | Operation::PropertyKey { .. }
        | Operation::Equality { .. }
        | Operation::Binary { .. }
        | Operation::CompareJump { .. }) => admitted_arm!(
            KIND,
            GenericKinds_,
            super::generic::step_of::<KIND, _, _>(stage, frame, generic)
        ),
        rest => step_of_wasm_jumps::<KIND, _, _>(stage, frame, rest),
    }
}

/// The Wasm i32 jump arms of `step_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_wasm_jumps<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        #[cfg(not(stencil_build))]
        Operation::WasmJump(jump) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::WasmJump_,
            super::wasm_jump::step(stage, frame, jump)
        ),
        #[cfg(not(stencil_build))]
        Operation::BranchTable(table) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::BranchTable_,
            super::wasm_jump::branch_table(stage, frame, table)
        ),
        rest => step_of_calls::<KIND, _, _>(stage, frame, rest),
    }
}

/// The call, return and suspension arms of `step_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_calls<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        call @ (Operation::Call(_) | Operation::Return { .. }) => admitted_arm!(
            KIND,
            CallKinds_,
            call_step_of::<KIND, _, _>(stage, frame, call)
        ),
        #[cfg(not(stencil_build))]
        call @ Operation::Suspend { .. } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Suspend_,
            call_step_of::<KIND, _, _>(stage, frame, call)
        ),
        rest => step_of_registers::<KIND, _, _>(stage, frame, rest),
    }
}

/// The register arms of `step_of`: moves, constants, locals, `!`, `Nop` and the safepoint.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_registers<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        register @ (Operation::Move { .. }
        | Operation::LoadConst { .. }
        | Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. }
        | Operation::LoadLocalChecked { .. }
        | Operation::StoreLocalChecked { .. }
        | Operation::InitializeLocal { .. }
        | Operation::LogicalNot { .. }
        | Operation::Safepoint { .. }
        | Operation::Nop) => admitted_arm!(
            KIND,
            RegisterKinds_,
            register_step_of::<KIND, _, _>(stage, frame, register)
        ),
        rest => step_of_names::<KIND, _, _>(stage, frame, rest),
    }
}

/// The environment, global, capture, protocol and iteration arms of `step_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_names<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        names @ (Operation::LoadEnvLocal { .. }
        | Operation::StoreEnvLocal { .. }
        | Operation::ArgumentsLength { .. }
        | Operation::ArgumentGet { .. }
        | Operation::GlobalTypeof { .. }
        | Operation::GlobalWrite { .. }
        | Operation::GlobalLexicalLoad { .. }
        | Operation::GlobalLexicalStore { .. }
        | Operation::LoadName { .. }
        | Operation::Protocol { .. }
        | Operation::ForInNext { .. }
        | Operation::EnumeratedGet { .. }
        | Operation::SpreadCall { .. }
        | Operation::SuperCall { .. }
        | Operation::LoadCapture { .. }
        | Operation::StoreCapture { .. }
        | Operation::CloneEnv { .. }
        | Operation::IteratorCleanupPush { .. }
        | Operation::IteratorCleanupPop
        | Operation::SetFunctionName { .. }) => admitted_arm!(
            KIND,
            NamesKinds_,
            super::names::step_of::<KIND, _, _>(stage, frame, names)
        ),
        rest => step_of_superinstructions::<KIND, _, _>(stage, frame, rest),
    }
}

/// The superinstruction arm of `step_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_superinstructions<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        #[cfg(not(stencil_build))]
        Operation::SuperConstArrayObject2(pair) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::SuperConstArrayObject2_,
            super::superinstructions::step(stage, frame, pair)
        ),
        rest => step_of_guards::<KIND, _, _>(stage, frame, rest),
    }
}

/// The tier guard and back edge arms of `step_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_guards<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        guard @ (Operation::GuardIdentity { .. }
        | Operation::GuardRealm { .. }
        | Operation::GuardDeclared { .. }
        | Operation::GuardPrototype { .. }
        | Operation::GuardShape { .. }
        | Operation::GuardStores { .. }
        | Operation::BackEdge { .. }) => admitted_arm!(
            KIND,
            GuardKinds_,
            guard_step_of::<KIND, _, _>(stage, frame, guard)
        ),
        rest => step_of_values::<KIND, _, _>(stage, frame, rest),
    }
}

/// The value tail of `step_of`: the operations `value_step_of` owns, where `KIND` is none of the others.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_of_values<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::outside::<KIND, RoutedGroups_>() } {
        value_step_of::<KIND, _, _>(stage, frame, operation)
    } else {
        Step::Unresolved
    }
}

/// `step_of` for any operation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_of::<super::op_kind::Any_, S, F>(stage, frame, operation)
}

/// A delete or an element access: the keyed operations (`step`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn keyed_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Delete {
            destination,
            base,
            key,
            strict,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Delete_,
            match strict {
                true => super::delete::step::<_, _, Strict>(stage, frame, destination, [base, key]),
                false => super::delete::step::<_, _, Sloppy>(stage, frame, destination, [base, key]),
            }
        ),
        element => excluded_arm!(
            KIND,
            super::op_kind::kind_types::Delete_,
            super::element_rows::step_of::<KIND, _, _>(stage, frame, element)
        ),
    }
}

/// `Throw` of register `source`: the frame's raise as its control, where the frame raises it; a frame
/// that does not leaves it to the general step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn raise_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
) -> Step<S::Word, F::Control> {
    match frame.raise(stage, source) {
        Some(control) => Step::Control(control),
        None => Step::Unresolved,
    }
}
