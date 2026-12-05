//! The call, construction, return and suspension operations of `step`: the operations that enter or
//! leave an activation.
use super::*;

/// A call, a construction, a return or a suspension: the operations that leave or enter an
/// activation (`step`).
#[inline(always)]
pub(super) fn call_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Call(CallOperation::Site(site)) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::CALL]) } {
                super::invoke::invoke(stage, frame, frame.miss(), site)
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
        Operation::Call(operation) => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::CALL]) } {
                super::protocol::step(stage, frame.miss(), operation)
            } else {
                unreachable!()
            }
        }
        rest => suspend_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The suspension arm of `call_step_of`, and its catch-all.
#[inline(always)]
fn suspend_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        #[cfg(not(stencil_build))]
        Operation::Suspend {
            kind,
            destination,
            value,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::SUSPEND]) } {
                super::suspend::suspend(stage, frame, kind, destination, value)
            } else {
                unreachable!()
            }
        }
        _ => {
            if const {
                super::op_kind::outside(
                    KIND,
                    &[
                        super::op_kind::CALL,
                        super::op_kind::RETURN,
                        super::op_kind::CALL,
                    ],
                )
            } {
                unreachable!("`step` sends only calls, returns and suspensions")
            } else {
                unreachable!()
            }
        }
    }
}

/// `call_step_of` for any operation.
#[inline(always)]
fn call_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    call_step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `Return` of `source`: a raw record's word completes through `Frame::return_raw`
/// (`Frame::returns_raw`), any other register through `Frame::ret`. Both leave the function, so
/// both answer `Step::Control`, or `Step::Unresolved` where the frame does not complete them.
#[inline(always)]
pub(super) fn return_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
) -> Step<S::Word, F::Control> {
    if frame.returns_raw() {
        frame
            .return_raw(stage, source)
            .map_or(Step::Unresolved, Step::Control)
    } else {
        super::invoke::ret(stage, frame, source)
    }
}
