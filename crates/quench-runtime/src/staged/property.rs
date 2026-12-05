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

pub use frame::PropertyFrame;
pub(super) use owned::guard_receiver_shape;
pub use plan::{
    Arm, EntryKind, FieldPlan, NoPlans, Owner, PlanSource, PrototypeProof, StoreArm, StoreJoin,
    StorePlan,
};
#[cfg(test)]
pub(super) use read::read_with;
pub use read::receiver;
pub(super) use read::{base_word, get_field};
pub(super) use slots::guard_receiver_layout;
pub(super) use step::property_step_of;
