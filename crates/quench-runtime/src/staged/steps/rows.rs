//! Operation families shared by runtime rows and stencils. The const kind selects the reachable arms.
use super::calls::return_step;
use super::dispatch::{keyed_step_of, raise_step};
use super::locals::local_step_of;
use super::registers::register_step_of;
use super::values::{load_callee, require_object_coercible};
use super::*;

/// The kinds of a flow row's register operations (`step_flow_of`).
const FLOW_REGISTER_KINDS: &[u16] = &[
    super::op_kind::MOVE,
    super::op_kind::LOAD_CONST,
    super::op_kind::NOP,
];

/// The kinds a value row runs itself: any other kind is unresolved on its row (`step_value_of`).
const VALUE_ROW_KINDS: &[u16] = &[
    super::op_kind::REQUIRE_OBJECT_COERCIBLE,
    super::op_kind::LOAD_THIS,
    super::op_kind::LOAD_CALLEE,
    super::op_kind::REQUIRE_ITERATOR_RESULT,
];

/// The kinds a flow row leaves to the general step (`step_flow_of`'s catch-all).
const FLOW_OUTSIDE_KINDS: &[u16] = &[
    super::op_kind::JUMP,
    super::op_kind::JUMP_IF,
    super::op_kind::COUNTED_LOOP,
    super::op_kind::MOVE,
    super::op_kind::LOAD_CONST,
    super::op_kind::NOP,
    super::op_kind::THROW,
    super::op_kind::RETURN,
];

/// `step` of a flow row (`RowStep::Flow`); any other operation is unresolved.
#[inline(always)]
pub(crate) fn step_flow_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Jump => admitted_arm!(
            KIND,
            &[super::op_kind::JUMP],
            Step::Control(frame.jump(stage))
        ),
        Operation::CountedLoop { phase, window } => admitted_arm!(
            KIND,
            &[super::op_kind::COUNTED_LOOP],
            super::counted_loop::step(stage, frame, phase, window)
        ),
        Operation::JumpIf {
            register,
            taken,
            truth,
        } => admitted_arm!(
            KIND,
            &[super::op_kind::JUMP_IF],
            jump_if(stage, frame, register, taken, truth)
        ),
        rest => step_flow_rest_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The register and exit arms of `step_flow_of`, and its catch-all.
#[inline(always)]
fn step_flow_rest_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        flow @ (Operation::Move { .. } | Operation::LoadConst { .. } | Operation::Nop) => {
            admitted_arm!(
                KIND,
                FLOW_REGISTER_KINDS,
                register_step_of::<KIND, _, _>(stage, frame, flow)
            )
        }
        Operation::Throw { source } => admitted_arm!(
            KIND,
            &[super::op_kind::THROW],
            raise_step(stage, frame, source)
        ),
        Operation::Return { source } => admitted_arm!(
            KIND,
            &[super::op_kind::RETURN],
            return_step(stage, frame, source)
        ),
        _ => excluded_arm!(KIND, FLOW_OUTSIDE_KINDS, Step::Unresolved),
    }
}

/// `step` of a value row (`RowStep::Value`).
#[inline(always)]
pub(crate) fn step_value_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::RequireObjectCoercible { register } => admitted_arm!(
            KIND,
            &[super::op_kind::REQUIRE_OBJECT_COERCIBLE],
            require_object_coercible(stage, frame, register)
        ),
        Operation::LoadThis { destination } => admitted_arm!(
            KIND,
            &[super::op_kind::LOAD_THIS],
            load_this(stage, frame, destination, frame.miss())
        ),
        rest => step_value_rest_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The callee and iterator-result arms of `step_value_of`, and its catch-all.
#[inline(always)]
fn step_value_rest_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LoadCallee { destination } => admitted_arm!(
            KIND,
            &[super::op_kind::LOAD_CALLEE],
            load_callee(stage, frame, destination)
        ),
        Operation::RequireIteratorResult { register } => admitted_arm!(
            KIND,
            &[super::op_kind::REQUIRE_ITERATOR_RESULT],
            super::iteration::require_iterator_result(stage, frame, register, frame.miss())
        ),
        _ => excluded_arm!(KIND, VALUE_ROW_KINDS, Step::Unresolved),
    }
}

/// `step` of a local row (`RowStep::Local`).
#[inline(always)]
pub(crate) fn step_local_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    local_step_of::<KIND, _, _>(stage, frame, operation)
}

/// `step` of a numeric row (`RowStep::Number`).
#[inline(always)]
pub fn step_number_of<const KIND: u16, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Number(operation) => admitted_arm!(
            KIND,
            &[super::op_kind::NUMBER],
            numeric::step(stage, frame, operation)
        ),
        _ => excluded_arm!(KIND, &[super::op_kind::NUMBER], Step::Unresolved),
    }
}

/// `step` of a names row (`RowStep::Names`).
#[inline(always)]
pub(crate) fn step_names_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    super::names::step_of::<KIND, _, _>(stage, frame, operation)
}

/// `step` of a property row (`RowStep::Property`).
#[inline(always)]
pub(crate) fn step_property_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    super::property::property_step_of::<KIND, _, _>(stage, frame, operation)
}

/// `step` of a keyed row (`RowStep::Keyed`).
#[inline(always)]
pub(crate) fn step_keyed_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    keyed_step_of::<KIND, _, _>(stage, frame, operation)
}

/// `step` of a generic row (`RowStep::Generic`).
#[inline(always)]
pub(crate) fn step_generic_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    super::generic::step_of::<KIND, _, _>(stage, frame, operation)
}
