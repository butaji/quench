//! The named-property family as staged rows: `GetField` in every form (own slot, prototype
//! slot, prototype constant, polymorphic arms, nested chains, a VM probe behind a fast plan),
//! `SetField` and `StoreField` (own slots in place by shape arms, a loop's projected slot, the
//! VM's own-field, bound-slot and adding stores), `Delete` and `in`. A site's proved plan is
//! static data (`FieldPlan`, `StorePlan`); each row runs it once over a stage, so the interpreter
//! (`Concrete`) and every specializer (`Emit`) read one definition of each read and store.
//! Whatever the plan cannot prove is an explicit `PropertyFrame` call-out to the VM's helper,
//! never a second copy of the lookup. What a tier proved of an object before the row runs (its
//! record, its shape, its layout) is read back through the frame, so a guard the frame holds
//! the proof of is not emitted twice.

#[path = "property/callout.rs"]
mod callout;
#[path = "property/frame.rs"]
mod frame;
#[path = "property/owned.rs"]
mod owned;
#[path = "property/plan.rs"]
mod plan;
#[path = "property/read.rs"]
mod read;
#[path = "property_slots.rs"]
mod slots;
#[path = "property/step.rs"]
mod step;

use crate::staged::ArenaStage;
#[cfg(not(stencil_build))]
use crate::vm::engine_types::FieldSiteTier;
use callout::callout_read;
use read::{arms_at, hold_arms, nested_read, proven_arm, record_read};

pub use frame::PropertyFrame;
pub(super) use owned::guard_receiver_shape;
pub use plan::{
    Arm, EntryLookup, FieldPlan, NoPlans, OwnRead, Owner, PlanSource, PrototypeProof, ReadPlan, StoreArm, StoreJoin,
    StorePlan,
};
pub use read::{DirectRead, receiver};
pub use step::property_step_with;
#[cfg(stencil_build)]
pub(crate) use read::{inherited, ops_read};
pub(super) use read::{base_word, get_field};
pub(super) use slots::guard_receiver_layout;
#[cfg(stencil_build)]
pub(super) use step::{get_step, host_get_step, set_step, store_step};
pub(super) use step::{PropertyKinds_, property_step_of};

/// The value `plan` reads from `owner`'s `object`, or a leave at `miss`; `readable` where the
/// plan admits a function's record as the receiver. Inlined, so a tier whose plan is static data
/// (a stencil row's) folds the match to its one arm; every other plan is read out of line.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn read_with<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    plan: FieldPlan<'_>,
    miss: S::Miss,
) -> Option<S::Word> {
    match plan {
        FieldPlan::Arms(list) => {
            stage.heap_read();
            let at = frame.receiver_record(stage, owner, object, readable, miss)?;
            hold_arms(stage, frame, list, miss)?;
            stage.heap_read();
            let hit = frame
                .proven_shape(stage, owner)
                .and_then(|shape| list.iter().find(|arm| arm.shapes.contains(&shape)));
            match hit {
                Some(arm) => proven_arm(stage, arm, at, miss),
                None => arms_at(stage, list, at, !readable, miss),
            }
        }
        other => read_other_plan(stage, frame, (owner, readable), object, other, miss),
    }
}

/// The reads of every plan other than the inline arms: the out-of-line fallback of `read_with`.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn read_other_plan<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    plan: FieldPlan<'_>,
    miss: S::Miss,
) -> Option<S::Word> {
    match plan {
        FieldPlan::Arms(_) => unreachable!("the arms plan is read inline by `read_with`"),
        FieldPlan::Ops(_)
        | FieldPlan::Inherited { .. }
        | FieldPlan::Hinted { .. } => {
            record_read(stage, frame, (owner, readable), object, plan, miss)
        }
        FieldPlan::Readable(_) | FieldPlan::Probed { .. } | FieldPlan::Chain(_) => {
            nested_read(stage, frame, (owner, readable), object, plan, miss)
        }
        FieldPlan::Entry { .. } |
        FieldPlan::Known { .. } |
        FieldPlan::Host { .. } |
        FieldPlan::Geometry { .. } |
        FieldPlan::Length { .. } |
        FieldPlan::Private { .. } |
        FieldPlan::Sealed { .. } => callout_read(stage, frame, owner, object, plan, miss),
    }
}

/// Primitives for resolving a local-slot `GetField` past its fast own-field hint.
#[cfg(not(stencil_build))]
pub trait LocalFieldMiss {
    type Value: Copy;
    fn target_object(&self) -> Option<Self::Value>;
    /// The site tier of a local-slot `GetField` miss (`step_local_field_miss_of`).
    fn site_tier(&self) -> FieldSiteTier;
    fn hit_own(&mut self, object: Self::Value) -> Option<Self::Value>;
    fn hit_holder(&mut self, object: Self::Value) -> Option<Self::Value>;
    fn hit_inherited(&mut self, object: Self::Value) -> Option<Self::Value>;
    fn bind_own(&mut self, object: Self::Value);
    fn plain(&mut self, object: Self::Value) -> Option<Self::Value>;
}

/// Resolves a local `GetField` miss: tries the site's cached tier (binding `Own` hints on hit),
/// then non-effectful plain field/length lookup (`None` hands off to the row miss handler).
#[cfg(not(stencil_build))]
#[inline]
pub fn step_local_field_miss_of<S: LocalFieldMiss>(stage: &mut S) -> Option<S::Value> {
    let object = stage.target_object()?;
    let cached = match stage.site_tier() {
        FieldSiteTier::Own => {
            let hit = stage.hit_own(object);
            if hit.is_some() {
                stage.bind_own(object);
            }
            hit
        }
        FieldSiteTier::Holder => stage.hit_holder(object),
        FieldSiteTier::Inherited => stage.hit_inherited(object),
        FieldSiteTier::Nested | FieldSiteTier::General |
        FieldSiteTier::Getter | FieldSiteTier::Polymorphic => None,
    };
    cached.or_else(|| stage.plain(object))
}
