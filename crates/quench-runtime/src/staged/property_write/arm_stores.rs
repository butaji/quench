//! The stores through a receiver's shape arms: the in-place store of a value into an own slot
//! the shape proves, through the flat run a read kept, the record's raw double, or the arm's
//! tagged run.

use super::super::ic::{self, Reached};
use super::super::property::{guard_receiver_layout, guard_receiver_shape};
use super::super::store::{admit_named, own_store_proved, own_store_raw, slot_holds, uncallable};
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
/// raw double, the kept flat run, or the arm's own record takes the value.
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
    let shaped = guard_receiver_shape(stage, frame, (owner, true), &at, arm.shape, miss)?;
    if let (true, Some(number)) = (arm.raw_double, value.2) {
        let at = Reached {
            shaped: Some(shaped),
            ..at
        };
        return raw_through_layout(stage, frame, (owner, &at), arm, number, miss);
    }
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

/// The type a store through `arm` writes `value` under: the arm's `holds` type once the value passes
/// the test its slot demands (a value the slot may not hold leaves at `miss`), else `fact`.
#[inline(always)]
fn arm_fact<S: Stage>(
    stage: &mut S,
    arm: StoreArm,
    value: S::Word,
    fact: Type,
    miss: S::Miss,
) -> Option<Type> {
    let Some(holds) = arm.holds else {
        return Some(fact);
    };
    let held = slot_holds(stage, value, holds);
    stage.guard(held, miss)?;
    Some(holds)
}

/// The tagged store of `arm` into the kept flat run at `base` of `object`: the arm's type test
/// where the slot's type may not hold the value, the barrier's gate for a reference, the word.
#[inline(always)]
fn tagged_through_layout<S: Stage>(
    stage: &mut S,
    (base, object): (S::Word, S::Word),
    arm: StoreArm,
    (value, fact, _): Stored<S::Word>,
    named: Option<S::Cond>,
    miss: S::Miss,
) -> Option<()> {
    let value = value?;
    let fact = arm_fact(stage, arm, value, fact, miss)?;
    let offset = stage
        .site(u64::from(arm.slot) * crate::heap::NATIVE_OBJECT_LAYOUT.property_value_size as u64);
    let address = stage.add_imm(base, offset);
    if let Some(named) = named {
        // The kept run holds the slot: a quiet store writes and overwrites no callable.
        let old = stage.load_u64(
            super::super::region::Region::ObjectSlots.mutable(),
            address,
            0,
        );
        let (fresh, kept) = (uncallable(stage, value), uncallable(stage, old));
        let quiet = stage.all(fresh, kept);
        let admitted = stage.any(named, quiet);
        stage.guard(admitted, miss)?;
    }
    let id = stage.and_imm(object, u64::from(u32::MAX));
    super::super::slot_store::held_gate_open(stage, id, (value, fact), miss)?;
    super::super::slot_store::store_word(
        stage,
        address,
        value,
        crate::typed_ir::Representation::Tagged,
    );
    Some(())
}

/// The binary64 word `number` into the raw-double slot of `arm` of `owner`'s record `at`, whose
/// shape the caller proved: through the layout the frame kept of the object (a read of it proved
/// its run wide), else the one this store proves and keeps, as a read does (`property::kept_slot`).
#[inline(always)]
fn raw_through_layout<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, at): (Owner, &Reached<S::Word, S::Cond>),
    arm: StoreArm,
    number: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let layout = raw_slot_layout(stage, frame, (owner, at), arm, miss)?;
    let super::super::object::Slots::Flat(base) = layout.slots else {
        return own_store_raw(stage, at.record, arm.slot, number, miss);
    };
    let offset = stage
        .site(u64::from(arm.slot) * crate::heap::NATIVE_OBJECT_LAYOUT.property_value_size as u64);
    let address = stage.add_imm(base, offset);
    super::super::slot_store::store_word(
        stage,
        address,
        number,
        crate::typed_ir::Representation::Float64,
    );
    Some(())
}

/// The layout a raw store writes `owner`'s object through: the one a read kept of its exact shape,
/// else the one this store proves and keeps.
#[inline(always)]
fn raw_slot_layout<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, at): (Owner, &Reached<S::Word, S::Cond>),
    arm: StoreArm,
    miss: S::Miss,
) -> Option<super::super::object::Layout<S::Word, S::Cond>> {
    let storage_len = usize::from(arm.slot) + 1;
    let kept = frame
        .kept_layout(owner, arm.shape)
        .filter(|layout| usize::from(arm.slot) < layout.storage_len);
    if let Some(layout) = kept {
        return Some(layout);
    }
    let layout = ic::slot_layout(stage, at, super::super::Form::Arena, storage_len, miss)?;
    frame.keep_layout(
        owner,
        (
            arm.shape,
            at.shaped
                .expect("a slot store follows the guard of its shape")
                .fact(),
        ),
        layout,
    );
    Some(layout)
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
    (value, fact, _): Stored<S::Word>,
    named: Option<S::Cond>,
    miss: S::Miss,
) -> Option<()> {
    let value = value?;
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
    (value, fact, number): Stored<S::Word>,
    named: Option<S::Cond>,
    miss: S::Miss,
) -> Option<()> {
    if arm.raw_double {
        return raw_arm_store(stage, record, arm, number, miss);
    }
    let value = value?;
    let fact = arm_fact(stage, arm, value, fact, miss)?;
    admit_named(stage, named, (record, arm.slot), value, miss)?;
    let id = stage.and_imm(object, u64::from(u32::MAX));
    own_store_proved(stage, record, id, arm.slot, (value, fact), miss)
}

/// The raw-double store into `arm`'s slot of `record`: a frame with no binary64 view of the value
/// leaves, and an open storage form takes the store only over a flat run.
#[inline(always)]
fn raw_arm_store<S: Stage>(
    stage: &mut S,
    record: S::Word,
    arm: StoreArm,
    number: Option<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    let Some(number) = number else {
        leave(stage, miss)?;
        return Some(());
    };
    if arm.unformed {
        // The site left the form open: a packed record holds no run to store into.
        let inline = super::super::object::inline_storage(stage, record);
        let flat = stage.not(inline);
        stage.guard(flat, miss)?;
    }
    own_store_raw(stage, record, arm.slot, number, miss)
}
