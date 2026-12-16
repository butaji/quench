//! The plans a frame answers by a callout of its VM: the frame's proved value, its host read, its
//! geometry, length, entry lookup or private name, and a sealed record's place.

use super::super::{ArenaStage, CallKind, optic::Lens};
use super::{FieldPlan, Owner, PropertyFrame};

/// The plans the frame answers by a callout of its VM: a proved value, a host read, a geometry,
/// a length, an entry lookup, a private name, a sealed record's place.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn callout_read<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    owner: Owner,
    object: S::Word,
    plan: FieldPlan<'_>,
    miss: S::Miss,
) -> Option<S::Word> {
    match plan {
        FieldPlan::Known => frame.known_value(stage, owner),
        FieldPlan::Host { atom, site } => {
            stage.heap_read();
            stage.call(CallKind::Guest);
            frame.field_probe(stage, owner, object, atom, site, miss)
        }
        FieldPlan::Geometry { atom } => {
            stage.heap_read();
            frame.geometry_read(stage, object, atom, miss)
        }
        FieldPlan::Length => {
            stage.heap_read();
            frame.length_read(stage, object, miss)
        }
        FieldPlan::Entry(kind) => {
            stage.heap_read();
            stage.call(CallKind::Guest);
            frame.field_entry(stage, owner, object, kind, miss)
        }
        FieldPlan::Private { atom } => {
            stage.heap_read();
            frame.private_field(stage, object, atom, miss)
        }
        FieldPlan::Sealed(place) => Some(place.field_lens().get(stage, object)),
        _ => unreachable!(),
    }
}
