//! The reads an owner's proof answers: a shape guard the frame already holds emits nothing, an
//! own slot reads through the layout the frame kept or proves and keeps, and a direct receiver's
//! arena slot reads through its own word.

use super::super::Shaped;
use super::super::Stage;
use super::super::ic::{self, IcOp, Reached};
use super::super::object::Form;
use super::slots::{self, formed_slot, kept_slot, word_formed_slot};
use super::{Owner, PropertyFrame};
use crate::typed_ir::Representation;

/// Continues where `owner`'s object has exact shape `shape`: a proof the frame holds emits
/// nothing, else the guard is made and recorded. `direct` where the receiver is a direct object.
#[inline(always)]
pub(in crate::staged) fn guard_receiver_shape<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    at: &Reached<S::Word, S::Cond>,
    shape: u32,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    if let Some((proven, fact)) = frame.proven_shape(stage, owner)
        && proven == shape
    {
        return Some(Shaped::by_fact(at.record, fact));
    }
    let shaped = ic::guard_shape(stage, at, shape, miss)?;
    frame.prove_shape(stage, owner, (shape, shaped), direct);
    Some(shaped)
}

/// `run_owned` of `FieldPlan::Own`: the layout guard and the slot it proves.
#[inline(always)]
pub(super) fn own_slot<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    owned: (Owner, bool),
    at: &Reached<S::Word, S::Cond>,
    (layout, slot): (u32, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    // `run_owned`'s arm of the same two ops.
    word_formed_slot(
        stage,
        frame,
        owned,
        at,
        layout,
        (slot, Representation::Tagged, usize::from(slot) + 1),
        miss,
    )
}

/// `ops` over the record `at` reached, where a leading shape guard is the owner's proof: its
/// own-slot load reads through the layout the frame kept, or proves and keeps it.
#[inline(always)]
pub(super) fn run_owned<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    ops: &[IcOp<'_>],
    (at, records): (Reached<S::Word, S::Cond>, Option<S::Word>),
    miss: S::Miss,
) -> Option<S::Word> {
    match ops {
        [
            IcOp::GuardLayout(word),
            IcOp::LoadSlot {
                slot,
                storage_len,
                rep,
                ..
            },
        ] => word_formed_slot(
            stage,
            frame,
            (owner, direct),
            &at,
            *word,
            (*slot, *rep, *storage_len),
            miss,
        ),
        [
            IcOp::GuardImageLayout(key),
            IcOp::LoadSlot {
                slot,
                storage_len,
                rep,
                ..
            },
        ] => slots::image_layout_slot(
            stage,
            frame,
            (owner, true),
            &at,
            *key,
            (*slot, *rep, *storage_len),
            miss,
        ),
        [IcOp::GuardShape(shape), rest @ ..] => shape_guarded_run(
            stage,
            frame,
            (owner, direct),
            at,
            (*shape, rest),
            records,
            miss,
        ),
        _ => ic::run(stage, ops, at, records, miss),
    }
}

/// The ops after the shape guard `shape` of `run_owned`: a direct receiver's arena slot forms
/// through its own word where the frame has not proved the shape, else the guard is made and
/// recorded, and the slot or the rest of the ops read through it.
#[inline(always)]
fn shape_guarded_run<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    at: Reached<S::Word, S::Cond>,
    (shape, rest): (u32, &[IcOp<'_>]),
    records: Option<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    if direct
        && let [
            IcOp::LoadSlot {
                slot,
                form: Form::Arena,
                rep,
                storage_len,
            },
        ] = rest
        && frame.proven_shape(stage, owner).map(|(proven, _)| proven) != Some(shape)
        && frame.kept_layout(owner, shape).is_none()
    {
        return formed_slot(
            stage,
            frame,
            (owner, direct, shape),
            &at,
            (*slot, *rep, *storage_len),
            miss,
        );
    }
    let at = Reached {
        shaped: Some(guard_receiver_shape(
            stage,
            frame,
            (owner, direct),
            &at,
            shape,
            miss,
        )?),
        ..at
    };
    match rest {
        [
            IcOp::LoadSlot {
                slot,
                form,
                storage_len,
                rep,
            },
        ] => kept_slot(
            stage,
            frame,
            (owner, shape),
            &at,
            (*slot, *form, *storage_len, *rep),
            miss,
        ),
        _ => ic::run_unrolled(stage, rest, at, records, miss),
    }
}
