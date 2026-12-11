//! The stores through a receiver's shape arms: the in-place store of a value into an own slot
//! the shape proves, through the flat run a read kept, or the arm's tagged run.

use super::super::ic::{self, Reached};
use super::super::property::{guard_receiver_layout, guard_receiver_shape};
use super::super::store::{admit_named, own_store_proved};
use super::*;

/// The in-place store of `value`, of type `fact`, to `owner`'s `object`: the run's admission, the
/// receiver's record, then the arm that holds its shape. A single arm's shape guard is the
/// owner's proof; several are a switch on the shape word. Where a method cache may name the atom,
/// the arm admits the store once its shape is proved, if the store is quiet (`admit_named`).
#[inline(always)]
pub(super) fn in_place<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, object): (Owner, S::Word),
    arms: &[StoreArm],
    value: Stored<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    let named = frame.store_admission(stage, miss)?;
    let at = frame.receiver_record(stage, owner, object, false, miss)?;
    match arms {
        [arm] if arm.layout => layout_arm_store(
            stage,
            frame,
            (owner, object),
            &at,
            *arm,
            (value, named),
            miss,
        ),
        [arm] => shaped_arm_store(
            stage,
            frame,
            (owner, object),
            at,
            *arm,
            (value, named),
            miss,
        ),
        arms => arm_switch(stage, (&at, object), arms, value, named, miss),
    }
}

/// The store through an ahead image's layout arm (`StoreArm::layout`): the record's own word proves
/// the shape and the plain arena run, so the store writes the run with no form test.
#[inline(always)]
fn layout_arm_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, object): (Owner, S::Word),
    at: &Reached<S::Word, S::Cond>,
    arm: StoreArm,
    (value, named): (Stored<S::Word>, Option<S::Cond>),
    miss: S::Miss,
) -> Option<()> {
    guard_receiver_layout(stage, frame, (owner, true), at, arm.shape, miss)?;
    if let Some(base) = kept_flat(frame, owner, arm) {
        return tagged_through_layout(stage, (base, object), arm, value, named, miss);
    }
    arm_store_flat(stage, (at.record, object), arm, value, named, miss)
}

/// The store through a single exact-shape arm: its shape guard proves the owner's shape, then the
/// kept flat run or the arm's own record takes the value.
#[inline(always)]
fn shaped_arm_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, object): (Owner, S::Word),
    at: Reached<S::Word, S::Cond>,
    arm: StoreArm,
    (value, named): (Stored<S::Word>, Option<S::Cond>),
    miss: S::Miss,
) -> Option<()> {
    guard_receiver_shape(stage, frame, (owner, true), &at, arm.shape, miss)?;
    if let Some(base) = kept_flat(frame, owner, arm) {
        return tagged_through_layout(stage, (base, object), arm, value, named, miss);
    }
    arm_store(stage, (at.record, object), arm, value, named, miss)
}

/// The flat run a read of `owner`'s object of `arm`'s shape proved and the frame kept, where it
/// holds `arm`'s slot: a store through it needs neither the storage form nor the run tested again.
#[inline(always)]
fn kept_flat<S: Stage, F: PropertyFrame<S>>(
    frame: &F,
    owner: Owner,
    arm: StoreArm,
) -> Option<S::Word> {
    match frame
        .kept_layout(owner, arm.shape)
        .filter(|layout| usize::from(arm.slot) < layout.storage_len)?
        .slots
    {
        super::super::object::Slots::Flat(base) => Some(base),
        _ => None,
    }
}

/// The first of `arms` whose shape the record `at` has stores; the last arm's shape is the
/// guard of the whole.
#[inline(always)]
fn arm_switch<S: Stage>(
    stage: &mut S,
    (at, object): (&Reached<S::Word, S::Cond>, S::Word),
    arms: &[StoreArm],
    value: Stored<S::Word>,
    named: Option<S::Cond>,
    miss: S::Miss,
) -> Option<()> {
    let (arm, rest) = arms.split_first()?;
    let exact = ic::shape_word(stage, at);
    let same = {
        let shape = stage.shape_site(arm.shape);
        stage.eq_imm(exact, shape)
    };
    if rest.is_empty() {
        stage.guard(same, miss)?;
        return arm_store(stage, (at.record, object), *arm, value, named, miss);
    }
    stage
        .choose_leaving(
            same,
            #[inline(always)]
            |stage| {
                arm_store(stage, (at.record, object), *arm, value, named, miss)
                    .map(|()| stage.constant(0))
            },
            #[inline(always)]
            |stage| {
                arm_switch(stage, (at, object), rest, value, named, miss)
                    .map(|()| stage.constant(0))
            },
        )
        .map(drop)
}

/// `arm_store` of a tagged arm whose layout the caller proved a plain arena run (`StoreArm::layout`):
/// the arm's type test, the method-cache admission and the gate, then the word into the run.
#[inline(always)]
fn arm_store_flat<S: Stage>(
    stage: &mut S,
    (record, object): (S::Word, S::Word),
    arm: StoreArm,
    (value, fact): Stored<S::Word>,
    named: Option<S::Cond>,
    miss: S::Miss,
) -> Option<()> {
    let fact = arm_fact(stage, arm, value, fact, miss)?;
    admit_named(stage, named, (record, arm.slot), value, miss)?;
    let id = stage.and_imm(object, u64::from(u32::MAX));
    super::super::store::own_store_flat_proved(stage, record, id, arm.slot, (value, fact), miss)
}

/// The store through one arm into `record` (the record of `object`), whose shape the caller
/// proved. A value the slot's type may not hold must be of the arm's `holds` type, else it
/// leaves at `miss` for the VM, which joins the slot's type; the shared own store then runs
/// under the narrowed fact.
#[inline(always)]
fn arm_store<S: Stage>(
    stage: &mut S,
    (record, object): (S::Word, S::Word),
    arm: StoreArm,
    (value, fact): Stored<S::Word>,
    named: Option<S::Cond>,
    miss: S::Miss,
) -> Option<()> {
    let fact = arm_fact(stage, arm, value, fact, miss)?;
    admit_named(stage, named, (record, arm.slot), value, miss)?;
    let id = stage.and_imm(object, u64::from(u32::MAX));
    own_store_proved(stage, record, id, arm.slot, (value, fact), miss)
}
