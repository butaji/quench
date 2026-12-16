//! The reads an owner's proof answers: a shape guard the frame already holds emits nothing, an
//! own slot reads through the layout the frame kept or proves and keeps it, and a direct
//! receiver's arena slot forms through its own word.

use quench_edge::ShapeId;

use super::super::Shaped;
use super::super::ic::{self, IcOp, Reached};
use super::super::object::Form;
use super::slots::{self, formed_slot, kept_slot, word_formed_slot};
use super::{Owner, PropertyFrame};
use crate::typed_ir::Rep;
use crate::staged::ArenaStage;

/// Continues where `owner`'s object has exact shape `shape`: a proof the frame holds emits
/// nothing, else the guard is made and recorded. `direct` where the receiver is a direct object.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn guard_receiver_shape<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    at: &mut Reached<S::Word, S::Cond>,
    shape: ShapeId,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    if frame.proven_shape(stage, owner) == Some(shape) {
        return Some(Shaped::of_guard(at.record));
    }
    ic::retain_layout(stage, at, direct);
    let shaped = ic::guard_shape(stage, at, shape, miss)?;
    frame.prove_shape(stage, owner, (shape, shaped), direct);
    Some(shaped)
}

/// `run_owned` of `OwnRead`: the layout guard and the slot it proves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn own_slot<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    owned: (Owner, bool),
    at: &Reached<S::Word, S::Cond>,
    (layout, slot, form): (quench_edge::LayoutId, u16, Option<u32>),
    miss: S::Miss,
) -> Option<S::Word> {
    // `run_owned`'s arm of the same two ops.
    word_formed_slot(
        stage,
        frame,
        owned,
        at,
        (layout, form),
        (slot, Rep::Tagged, usize::from(slot) + 1),
        miss,
    )
}

/// `ops` over the record `at` reached, where a leading shape guard is the owner's proof: its
/// own-slot load reads through the layout the frame kept, or proves and keeps it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn run_owned<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    ops: &[IcOp<'_>],
    at: Reached<S::Word, S::Cond>,
    miss: S::Miss,
) -> Option<S::Word> {
    match ops {
        [IcOp::GuardShape(shape), rest @ ..] => shape_guarded_run(
            stage,
            frame,
            (owner, direct),
            at,
            (*shape, rest),
            miss,
        ),
        _ => layout_guarded_run(stage, frame, (owner, direct), at, ops, miss),
    }
}

/// The parts of an own slot load: its slot, its storage form, its length and its representation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn load_parts(op: &IcOp<'_>) -> Option<(u16, Form, usize, Rep)> {
    match op {
        IcOp::LoadSlot {
            slot,
            form,
            storage_len,
            rep,
        } => Some((*slot, *form, *storage_len, *rep)),
        _ => None,
    }
}

/// `ops` under a layout guard ahead of its slot (`GuardLayout`, `GuardImageLayout`), which the
/// frame reads through the layout it holds; any other ops run as they are.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn layout_guarded_run<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    at: Reached<S::Word, S::Cond>,
    ops: &[IcOp<'_>],
    miss: S::Miss,
) -> Option<S::Word> {
    match ops {
        [guard, load] => match (guard, load_parts(load)) {
            (IcOp::GuardLayout(word), Some((slot, _, storage_len, rep))) => word_formed_slot(
                stage,
                frame,
                (owner, direct),
                &at,
                (*word, None),
                (slot, rep, storage_len),
                miss,
            ),
            (IcOp::GuardImageLayout(key), Some((slot, _, storage_len, rep))) => {
                slots::image_layout_slot(
                    stage,
                    frame,
                    (owner, true),
                    &at,
                    *key,
                    (slot, rep, storage_len),
                    miss,
                )
            }
            _ => ic::run(stage, ops, at, miss),
        },
        _ => ic::run(stage, ops, at, miss),
    }
}

/// The arena load of `rest` that a direct receiver of `shape` forms through its own word: the
/// one whose shape the frame has not proved, and whose layout it holds no kept copy of.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn formable_arena_slot<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct, shape): (Owner, bool, ShapeId),
    rest: &[IcOp<'_>],
) -> Option<(u16, Rep, usize)> {
    let [
        IcOp::LoadSlot {
            slot,
            form: Form::Arena,
            rep,
            storage_len,
        },
    ] = rest
    else {
        return None;
    };
    (direct
        && frame.proven_shape(stage, owner) != Some(shape)
        && frame.kept_layout(owner, shape).is_none())
    .then_some((*slot, *rep, *storage_len))
}

/// The ops after the shape guard `shape` of `run_owned`: a formable arena slot reads through its
/// own word, else the guard is proved and kept.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
fn shape_guarded_run<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    mut at: Reached<S::Word, S::Cond>,
    (shape, rest): (ShapeId, &[IcOp<'_>]),
    miss: S::Miss,
) -> Option<S::Word> {
    if let Some((slot, rep, storage_len)) =
        formable_arena_slot(stage, frame, (owner, direct, shape), rest)
    {
        return formed_slot(
            stage,
            frame,
            (owner, direct, shape),
            &at,
            (slot, rep, storage_len),
            miss,
        );
    }
    let shaped = guard_receiver_shape(stage, frame, (owner, direct), &mut at, shape, miss)?;
    let at = Reached {
        shaped: Some(shaped),
        ..at
    };
    kept_run(stage, frame, (owner, shape), at, rest, miss)
}

/// The rest of a shape-guarded run once its guard is proved: a lone own load reads through the
/// layout the frame kept, and the ops run as they are otherwise.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn kept_run<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, shape): (Owner, ShapeId),
    at: Reached<S::Word, S::Cond>,
    rest: &[IcOp<'_>],
    miss: S::Miss,
) -> Option<S::Word> {
    if let [load] = rest
        && let Some((slot, form, storage_len, rep)) = load_parts(load)
    {
        return kept_slot(
            stage,
            frame,
            (owner, shape),
            &at,
            (slot, form, storage_len, rep),
            miss,
        );
    }
    ic::run_unrolled(stage, rest, at, miss)
}
