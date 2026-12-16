//! The callee and `this` of a direct call: the receiver the site binds, the callee's identity as the
//! plan proves it, and the `this` the callee runs with (`callee_this`).

use crate::staged::AllocKind;
use super::super::plan::{DirectPlan, Identity};
use super::super::property::get_field;
use super::super::protocol::{bind_this_with, guard_received};
use super::super::region::Region;
use super::super::{Callee, Invocation, PropertyFrame, Receiver, word_offset};
use super::CallFrame;
use crate::Value;
use crate::bytecode::{FieldBase, FieldLookup};
use crate::staged::ArenaStage;

/// The receiver `site` binds, a word of the caller's file or the activation's; `None` where the
/// frame cannot read it. A construction has none: its plan allocates it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn receiver_word<S: ArenaStage, F: CallFrame<S> + PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    file: S::Word,
    miss: S::Miss,
    receiver: Receiver,
) -> Option<S::Word> {
    match receiver {
        Receiver::Register(register) => {
            Some(stage.load_u64(Region::Frame.mutable(), file, word_offset(register)))
        }
        Receiver::Undefined => Some(stage.constant(Value::UNDEFINED.to_bits())),
        Receiver::This { path: None } => frame.field_this(stage, miss),
        Receiver::This { path: Some(_) } if const { !F::CALL_FORMS.general() } => None,
        Receiver::This {
            path: Some((atom, cache_site)),
        } => get_field(
            stage,
            frame,
            FieldBase::THIS,
            FieldLookup::Atom {
                atom,
                base: FieldBase::THIS,
                cache_site,
            },
            miss,
        ),
        Receiver::Base => frame.call_base(stage),
        Receiver::Allocated => None,
    }
}

/// The callee's word: read and checked once where its identity varies, a constant where the call's
/// form or the frame's proof fixes it, and a method loaded from the receiver through the frame's
/// property rows.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn callee_word<S: ArenaStage, F: CallFrame<S> + PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    file: S::Word,
    miss: S::Miss,
    (site, plan, receiver): (&Invocation, &DirectPlan, Option<S::Word>),
) -> Option<S::Word> {
    let held = match (site.callee, plan.identity) {
        (Callee::Register(register), Identity::Guarded(_)) => {
            stage.load_u64(Region::Frame.mutable(), file, word_offset(register))
        }
        (Callee::Method { .. }, Identity::Guarded(_)) if const { !F::CALL_FORMS.general() } => {
            return None;
        }
        (Callee::Method { atom, site: index }, Identity::Guarded(_)) => {
            stage.heap_read();
            frame.call_method(stage, receiver?, atom, index, miss)?
        }
        (_, identity) => {
            return Some(
                frame
                    .call_identity(stage)
                    .unwrap_or_else(|| stage.constant(identity.word())),
            );
        }
    };
    // One guard for the bound target: the callee is the one it holds, and its admission word is the
    // run's (`CallFrame::call_admission`), folded into one branch (`call::guard_bound_target`).
    let expected = frame
        .call_identity(stage)
        .unwrap_or_else(|| stage.constant(plan.identity.word()));
    let admission = frame.call_admission(stage);
    super::super::call::guard_bound_target(stage, held, expected, admission, miss)?;
    Some(held)
}

/// The callee's `this`: a construction's allocated receiver, or the receiver a call binds (a bound
/// function's own), after the callee's identity is proved.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in super::super) fn callee_this<S: ArenaStage, F: CallFrame<S> + PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    file: S::Word,
    miss: S::Miss,
    (site, plan): (&Invocation, &DirectPlan),
) -> Option<S::Word> {
    if plan.kind.allocates_receiver() {
        let held = callee_word(stage, frame, file, miss, (site, plan, None))?;
        stage.allocate(AllocKind::Record);
        let allocated = frame.call_receiver(stage, held)?;
        guard_received(stage, allocated, miss)?;
        return Some(allocated);
    }
    let receiver = receiver_word(stage, frame, file, miss, site.receiver)?;
    callee_word(stage, frame, file, miss, (site, plan, Some(receiver)))?;
    let this = plan
        .bound
        .map_or(receiver, |bound| stage.constant(bound.this));
    let binder = &mut *frame;
    let global = plan.sloppy.map(|global| {
        #[inline(always)] move |stage: &mut S| {
            binder
                .call_global(stage)
                .unwrap_or_else(|| stage.constant(global))
        }
    });
    let this = bind_this_with(stage, this, global, miss)?;
    frame.call_this_bound(stage, this, miss)?;
    Some(this)
}
