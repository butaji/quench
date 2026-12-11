//! The per-row `step` entries (`RowStep`): each runs the part of `step` one row kind can reach, with
//! a `_for_any` form for the whole of `step`.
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
        Operation::Jump => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::JUMP]) } {
                Step::Control(frame.jump(stage))
            } else {
                unreachable!()
            }
        }
        Operation::JumpIf {
            register,
            taken,
            truth,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::JUMP_IF]) } {
                jump_if(stage, frame, register, taken, truth)
            } else {
                unreachable!()
            }
        }
        flow @ (Operation::Move { .. } | Operation::LoadConst { .. } | Operation::Nop) => {
            if const { super::op_kind::admits(KIND, FLOW_REGISTER_KINDS) } {
                register_step_of::<KIND, _, _>(stage, frame, flow)
            } else {
                unreachable!()
            }
        }
        rest => step_flow_exit_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `Throw` and `Return` arms of `step_flow_of`, and its catch-all.
#[inline(always)]
fn step_flow_exit_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Throw { source } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::THROW]) } {
                raise_step(stage, frame, source)
            } else {
                unreachable!()
            }
        }
        Operation::Return { source } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::RETURN]) } {
                return_step(stage, frame, source)
            } else {
                unreachable!()
            }
        }
        _ => {
            if const { super::op_kind::outside(KIND, FLOW_OUTSIDE_KINDS) } {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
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
        Operation::RequireObjectCoercible { register } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::REQUIRE_OBJECT_COERCIBLE]) } {
                require_object_coercible(stage, frame, register)
            } else {
                unreachable!()
            }
        }
        Operation::LoadThis { destination } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::LOAD_THIS]) } {
                load_this(stage, frame, destination, frame.miss())
            } else {
                unreachable!()
            }
        }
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
        Operation::LoadCallee { destination } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::LOAD_CALLEE]) } {
                load_callee(stage, frame, destination)
            } else {
                unreachable!()
            }
        }
        Operation::RequireIteratorResult { register } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::REQUIRE_ITERATOR_RESULT]) } {
                super::iteration::require_iterator_result(stage, frame, register, frame.miss())
            } else {
                unreachable!()
            }
        }
        _ => {
            if const { super::op_kind::outside(KIND, VALUE_ROW_KINDS) } {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
    }
}

/// `step_flow_of` for any operation.
#[inline(always)]
pub fn step_flow<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_flow_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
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

/// `step_local_of` for any operation.
#[inline(always)]
pub fn step_local<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_local_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `step` of a numeric row (`RowStep::Number`).
#[inline(always)]
pub(crate) fn step_number_of<const KIND: u16, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Number(operation) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::NUMBER]) } {
                numeric::step(stage, frame, operation)
            } else {
                unreachable!()
            }
        }
        _ => {
            if const { super::op_kind::outside(KIND, &[super::op_kind::NUMBER]) } {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
    }
}

/// `step_number_of` for any operation.
#[inline(always)]
pub fn step_number<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_number_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `step_value_of` for any operation.
#[inline(always)]
pub fn step_value<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_value_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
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

/// `step_names_of` for any operation.
#[inline(always)]
pub fn step_names<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_names_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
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

/// `step_property_of` for any operation.
#[inline(always)]
pub fn step_property<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_property_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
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

/// `step_keyed_of` for any operation.
#[inline(always)]
pub fn step_keyed<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_keyed_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `step_keyed` of an element row (`Decoder::Element`): the element capability (`ElementFrame`) alone, which a
/// frame holding no host steps answers.
#[inline(always)]
pub fn step_element<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    super::element_rows::step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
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

/// `step_generic_of` for any operation.
#[inline(always)]
pub fn step_generic<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_generic_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

#[cfg(not(stencil_build))]
/// `step` of a Wasm i32 jump row (`RowStep::WasmJump`).
#[inline(always)]
pub(crate) fn step_wasm_jump_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::WasmJump(jump) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::WASM_JUMP]) } {
                super::wasm_jump::step(stage, frame, jump)
            } else {
                unreachable!()
            }
        }
        Operation::BranchTable(table) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::BRANCH_TABLE]) } {
                super::wasm_jump::branch_table(stage, frame, table)
            } else {
                unreachable!()
            }
        }
        _ => {
            if const {
                super::op_kind::outside(
                    KIND,
                    &[super::op_kind::WASM_JUMP, super::op_kind::BRANCH_TABLE],
                )
            } {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
    }
}

/// `step_wasm_jump_of` for any operation.
#[cfg(not(stencil_build))]
#[inline(always)]
pub fn step_wasm_jump<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    step_wasm_jump_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}
