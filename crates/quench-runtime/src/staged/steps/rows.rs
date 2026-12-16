//! Operation families shared by runtime rows and stencils. The const kind selects the reachable arms.
use crate::staged::op_kind::{KindGroup, kind_group};
use super::calls::return_step;
use crate::staged::{Sloppy, Strict};
use core::ops::ControlFlow;
use super::locals::local_step_of;
use super::registers::register_step_of;
use super::values::{load_callee, require_object_coercible};
use super::*;

// The kinds of a flow row's register operations (`step_flow_of`).
kind_group!(FlowRegisterKinds_ = super::op_kind::kind_types::Move_, super::op_kind::kind_types::LoadConst_, super::op_kind::kind_types::Nop_);

// The kinds a value row runs itself: any other kind is unresolved on its row (`step_value_of`).
kind_group!(ValueRowKinds_ = super::op_kind::kind_types::RequireObjectCoercible_, super::op_kind::kind_types::LoadThis_, super::op_kind::kind_types::LoadCallee_, super::op_kind::kind_types::RequireIteratorResult_);

/// `step` of a flow row (`RowStep::Flow`); any other operation is unresolved.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_flow_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let operation = match control_step::<KIND, _, _>(stage, frame, operation) {
        ControlFlow::Break(step) => return step,
        ControlFlow::Continue(rest) => rest,
    };
    match operation {
        flow @ (Operation::Move { .. } | Operation::LoadConst { .. } | Operation::Nop) => {
            admitted_arm!(
                KIND,
                FlowRegisterKinds_,
                register_step_of::<KIND, _, _>(stage, frame, flow)
            )
        }
        Operation::Return { source } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Return_,
            return_step(stage, frame, source)
        ),
        _ => Step::Unresolved,
    }
}

/// `step` of a value row (`RowStep::Value`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_value_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::RequireObjectCoercible { register } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::RequireObjectCoercible_,
            require_object_coercible(stage, frame, register)
        ),
        Operation::LoadThis { destination } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::LoadThis_,
            load_this(stage, frame, destination, frame.miss())
        ),
        rest => step_value_rest_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The callee and iterator-result arms of `step_value_of`, and its catch-all.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_value_rest_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LoadCallee { destination } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::LoadCallee_,
            load_callee(stage, frame, destination)
        ),
        Operation::RequireIteratorResult { register } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::RequireIteratorResult_,
            super::iteration::require_iterator_result(stage, frame, register, frame.miss())
        ),
        _ => excluded_arm!(KIND, ValueRowKinds_, Step::Unresolved),
    }
}

/// `step` of a local row (`RowStep::Local`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_local_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    local_step_of::<KIND, _, _>(stage, frame, operation)
}

/// `step` of a numeric row (`RowStep::Number`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_number_of<KIND: KindGroup, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Number(operation) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Number_,
            numeric::step::<KIND, _, _>(stage, frame, operation)
        ),
        _ => excluded_arm!(KIND, super::op_kind::kind_types::Number_, Step::Unresolved),
    }
}

/// `step` of a names row (`RowStep::Names`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_names_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    super::names::step_of::<KIND, _, _>(stage, frame, operation)
}

/// `step` of a property row (`RowStep::Property`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_property_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    super::property::property_step_of::<KIND, _, _>(stage, frame, operation)
}

/// `step` of a keyed row (`RowStep::Keyed`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_keyed_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    keyed_step_of::<KIND, _, _>(stage, frame, operation)
}

/// `step` of a generic row (`RowStep::Generic`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_generic_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    super::generic::step_of::<KIND, _, _>(stage, frame, operation)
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
