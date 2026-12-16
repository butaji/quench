//! The prototype-held reads of a record's field: a receiver whose exact shape and holder its
//! proof names, and a linked prototype whose constant is read under the link's check.
use super::super::super::ic::{self, IcOp, Reached};
use super::super::super::entry;
use super::super::owned::guard_receiver_shape;
use super::super::{Owner, PrototypeProof, PropertyFrame};
use crate::staged::ArenaStage;
use quench_edge::ShapeId;

/// A prototype-held read (`FieldPlan::Inherited`) of `owner`'s `object`: the receiver's exact
/// shape and the holder its proof names, then the constant the holder held.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn inherited<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    (shape, constants, proof): (ShapeId, &[(u32, u64)], PrototypeProof),
    miss: S::Miss,
) -> Option<S::Word> {
    stage.heap_read();
    let mut at = frame.receiver_record(stage, owner, object, readable, miss)?;
    match proof {
        PrototypeProof::Watched { holder } => {
            let shaped = guard_receiver_shape(stage, frame, (owner, !readable), &mut at, shape, miss)?;
            frame.hold_prototype(stage, holder, miss)?;
            let at = Reached {
                shaped: Some(shaped),
                ..Reached::bare(at.record)
            };
            ic::run(stage, &[IcOp::PrototypeConstants(constants)], at, miss)
        }
        PrototypeProof::Linked { expected_link } => {
            linked_constant(stage, &at, (shape, expected_link), constants, miss)
        }
    }
}

/// The constant of a `Linked` inherited read: the receiver's prototype link must still be
/// `expected_link` (checked on each read), and `constants` holds one value.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn linked_constant<S: ArenaStage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    (shape, expected_link): (ShapeId, u32),
    constants: &[(u32, u64)],
    miss: S::Miss,
) -> Option<S::Word> {
    let &[(_, value)] = constants else {
        return None;
    };
    entry::shape_link_matches(
        stage,
        at.record,
        (u64::from(shape.raw()), u64::from(expected_link)),
        miss,
    )
    .map(|linked| entry::held_constant(stage, linked, value))
}
