//! The call, construction, return and suspension operations of `step`: the operations that enter or
//! leave an activation.
use crate::staged::op_kind::KindGroup;
use super::*;

/// A call, a construction, a return or a suspension: the operations that leave or enter an
/// activation (`step`).
#[inline(always)]
pub(super) fn call_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Call(CallOperation::Site(site)) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Call_,
            super::invoke::invoke(stage, frame, frame.miss(), site)
        ),
        Operation::Return { source } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Return_,
            return_step(stage, frame, source)
        ),
        Operation::Call(operation) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Call_,
            super::protocol::step(stage, frame.miss(), operation)
        ),
        rest => suspend_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The suspension arm of `call_step_of`, and its catch-all.
#[inline(always)]
fn suspend_step_of<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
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
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Suspend_,
            super::suspend::suspend(stage, frame, kind, destination, value)
        ),
        _ => {
            if const { super::op_kind::outside::<KIND, CallArms_>() } {
                unreachable!("`step` sends only calls, returns and suspensions")
            } else {
                unreachable!()
            }
        }
    }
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
