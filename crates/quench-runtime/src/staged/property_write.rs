//! The named store as a staged row: the plan a site proved decides whether the value goes to
//! an own slot in place (by the first arm whose shape the receiver has), through the slot a
//! loop's entry projected, or to the VM, and which of the VM's entries completes what no arm
//! takes (its own-field hit, through the bound slot first, or its adding entries).

use quench_edge::Held;
use crate::staged::{AllocKind, CallKind};
use super::Stage;
use super::property::{
    Owner, PlanSource, PropertyFrame, StoreArm, StoreJoin, StorePlan, base_word,
};
use super::store::{own_store, slot_holds};
use crate::bytecode::{FieldBase, Register};
use crate::typed_ir::Type;

#[path = "property_write/arm_stores.rs"]
mod arm_stores;

/// A stored value: its tagged word and its type.
type Stored<W> = (W, Type);

/// The operands of one named store: the receiver register (`None` for `this`), the atom and site,
/// the value's tagged word, and the miss edge a failed guard leaves at.
type Operands<W, M> = (Option<Register>, (u32, u16), W, M);

/// `base.atom = value` through cache site `site`: the stored word, or a leave at `miss`.
/// `base` is a register, or the bound `this` for `None`; the `value` register is read tagged,
/// with the fact the frame proved of its type.
#[inline(always)]
pub(super) fn set_field<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base): (Register, Option<Register>),
    (atom, site): (u32, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    match frame.plans().store_plan(site) {
        Some(StorePlan::Sealed(place)) => {
            return sealed_store(stage, frame, (value, base), place, miss);
        }
        Some(StorePlan::Folded) => return Some(stage.constant(0)),
        _ => {}
    }
    let fact = frame.value_fact(value);
    let tagged = frame.tagged(stage, value);
    store_value(
        stage,
        frame,
        base,
        (tagged, fact),
        tagged,
        (atom, site),
        miss,
    )
}

/// `base.atom = value` of a word no register names, of type `fact`: the word, or a leave at `miss`.
#[inline(always)]
pub(super) fn store_word<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    (value, fact): (S::Word, Type),
    (atom, site): (u32, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    store_value(stage, frame, base, (value, fact), value, (atom, site), miss)
}

/// The store of `value` to its place of the sealed record `base` (or `this`) names: the value's word in
/// the place's representation (a binary64 place takes the Number word, `PropertyFrame::stored_number`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
fn sealed_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base): (Register, Option<Register>),
    place: super::sealed::Place,
    miss: S::Miss,
) -> Option<S::Word> {
    let record = base_word(
        stage,
        frame,
        base.map_or(FieldBase::THIS, FieldBase::register),
        miss,
    )?;
    let word = match place.held {
        super::sealed::Held::Float64 => frame.stored_number(stage, value, miss)?,
        super::sealed::Held::Optional => frame.stored_optional(stage, value)?,
        super::sealed::Held::Int32 | super::sealed::Held::Word | super::sealed::Held::Byte => {
            frame.read(stage, value)
        }
    };
    stage.heap_write();
    super::sealed::write(stage, record, place, word);
    Some(word)
}

/// The store of `stored` through `site`'s plan: in place by its arms, else by the VM's completion,
/// which reads the tagged word from `source`.
#[inline(always)]
fn store_value<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    stored: Stored<S::Word>,
    source: S::Word,
    (atom, site): (u32, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    let plans = frame.plans();
    let plan = plans.store_plan(site)?;
    store_planned(
        stage,
        frame,
        (base, (atom, site), source, miss),
        stored,
        plan,
    )
}

/// The store of `stored` through one plan: each plan's route, one arm per variant.
#[inline(always)]
fn store_planned<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    ctx: Operands<S::Word, S::Miss>,
    stored: Stored<S::Word>,
    plan: StorePlan<'_>,
) -> Option<S::Word> {
    match plan {
        StorePlan::Entry => entry_store(stage, frame, ctx),
        StorePlan::Own { arms, join } => arms_store(stage, frame, ctx, (arms, join), stored),
        StorePlan::Layout { id, slot, join } => {
            layout_store_answer(stage, frame, ctx, (id, slot, join), stored)
        }
        StorePlan::Hinted {
            id,
            slot,
            narrow,
            join,
        } => hinted_store_answer(stage, frame, ctx, (id, slot, narrow, join), stored),
        StorePlan::Polymorphic { id, slot } => {
            polymorphic_store_answer(stage, frame, ctx, (id, slot))
        }
        StorePlan::Cell { id, slot } => cell_store_answer(stage, frame, ctx, (id, slot)),
        StorePlan::Add => arms_store(stage, frame, ctx, (&[][..], StoreJoin::Add), stored),
        StorePlan::Host => arms_store(stage, frame, ctx, (&[][..], StoreJoin::Host), stored),
        StorePlan::Bound => arms_store(stage, frame, ctx, (&[][..], StoreJoin::Bound), stored),
        // A sealed store names its register (`set_field`); a word no register names has no sealed place here.
        StorePlan::Sealed(_) => None,
        StorePlan::Folded => Some(stage.constant(0)),
    }
}

/// The store through the slot a loop's entry projected (`StorePlan::Entry`): the VM's completion
/// reads the tagged word.
#[inline(always)]
fn entry_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (_, (_, site), value, miss): Operands<S::Word, S::Miss>,
) -> Option<S::Word> {
    stage.heap_write();
    frame
        .entry_slot_store(stage, site, value, miss)
        .map(|()| value)
}

/// The store of a layout site (`StorePlan::Layout`): in place where the record's own word proves its
/// layout, else the VM's completion of the tagged word.
#[inline(always)]
fn layout_store_answer<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, (atom, site), source, miss): Operands<S::Word, S::Miss>,
    (id, slot, join): (u32, u16, StoreJoin),
    (value, fact): Stored<S::Word>,
) -> Option<S::Word> {
    let at = receiver_at(stage, frame, base, miss)?;
    frame.stored(
        stage,
        at.0,
        miss,
        #[inline(always)]
        |stage, frame, miss| layout_store(stage, frame, at, (id, slot), value, miss),
        #[inline(always)]
        move |stage: &mut S, frame: &mut F, miss: S::Miss| {
            let value = source;
            vm_store(stage, frame, join, at, (atom, site), (value, fact), miss)
        },
    )?;
    Some(source)
}

/// The store of a hinted site (`StorePlan::Hinted`): the record's own hint stores in place, and a
/// refusal leaves to the VM's own-field store.
#[inline(always)]
fn hinted_store_answer<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, (atom, site), source, miss): Operands<S::Word, S::Miss>,
    (id, slot, narrow, join): (u32, u16, bool, StoreJoin),
    (_, fact): Stored<S::Word>,
) -> Option<S::Word> {
    let at = receiver_at(stage, frame, base, miss)?;
    let tagged = source;
    stage.heap_write();
    if frame
        .field_store_hinted(stage, at.1, site, tagged, (id, slot), narrow)
        .is_none()
    {
        vm_store(stage, frame, join, at, (atom, site), (tagged, fact), miss)?;
    }
    Some(source)
}

/// The store of a polymorphic site (`StorePlan::Polymorphic`): the record's own hint, the site's
/// polymorphic entries or the proved add completes it, and a refusal leaves at the miss edge.
#[inline(always)]
fn polymorphic_store_answer<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, (atom, site), source, miss): Operands<S::Word, S::Miss>,
    (id, slot): (u32, u16),
) -> Option<S::Word> {
    let at = receiver_at(stage, frame, base, miss)?;
    let tagged = source;
    stage.heap_write();
    stage.call(CallKind::Guest);
    frame.field_store_polymorphic(stage, at.1, atom, site, tagged, (id, slot))?;
    Some(source)
}

/// The store of a cell site (`StorePlan::Cell`): the receiver's object part, which the frame
/// reaches, takes the store in place past its layout guard and the receiver's own barrier.
#[inline(always)]
fn cell_store_answer<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, _, source, miss): Operands<S::Word, S::Miss>,
    (id, slot): (u32, u16),
) -> Option<S::Word> {
    let (owner, object) = receiver_at(stage, frame, base, miss)?;
    stage.heap_read();
    let reached = frame.receiver_record(stage, owner, object, false, miss)?;
    super::store::cell_own_store(
        stage,
        reached.record,
        (id, slot),
        source,
        miss,
        #[inline(always)]
        |stage, miss| {
            stage.heap_read();
            frame.cell_store_gate(stage, object, source, miss)
        },
    )?;
    Some(source)
}

/// The store through the arms of a plan (`join` where none holds): the in-place arms of the
/// receiver's shape, else the VM's completion.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
fn arms_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, (atom, site), source, miss): Operands<S::Word, S::Miss>,
    (arms, join): (&[StoreArm], StoreJoin),
    (value, fact): Stored<S::Word>,
) -> Option<S::Word> {
    let at = receiver_at(stage, frame, base, miss)?;
    let slow = #[inline(always)]
    move |stage: &mut S, frame: &mut F, miss: S::Miss| {
        let value = source;
        vm_store(stage, frame, join, at, (atom, site), (value, fact), miss)
    };
    if arms.is_empty() {
        slow(stage, frame, miss)?;
    } else {
        frame.stored(
            stage,
            at.0,
            miss,
            #[inline(always)]
            |stage, frame, miss| arm_stores::in_place(stage, frame, at, arms, (value, fact), miss),
            slow,
        )?;
    }
    Some(source)
}

/// The owner and word of the receiver a store addresses: `this`, or the register `base` names.
#[inline(always)]
fn receiver_at<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    miss: S::Miss,
) -> Option<(Owner, S::Word)> {
    let base = base.map_or(FieldBase::THIS, FieldBase::register);
    Some((Owner::of(base)?, base_word(stage, frame, base, miss)?))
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
    (value, fact): Stored<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    let fact = arm_fact(stage, arm, value, fact, miss)?;
    let offset = stage
        .site(u64::from(arm.slot) * crate::heap::NATIVE_OBJECT_LAYOUT.property_value_size as u64);
    let address = stage.add_imm(base, offset);
    let id = stage.and_imm(object, u64::from(u32::MAX));
    super::slot_store::held_gate_open(stage, id, (value, fact), miss)?;
    super::slot_store::store_word(
        stage,
        address,
        value,
        crate::typed_ir::Representation::Tagged,
    );
    Some(())
}

/// The in-place store of `value` to `owner`'s `object` of layout `id` (`StorePlan::Layout`):
/// the run's admission, the receiver's record, then the hinted own store, whose layout
/// compare is the whole shape and form proof.
#[inline(always)]
fn layout_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, object): (Owner, S::Word),
    (id, slot): (u32, u16),
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    frame.store_admitted(stage, miss)?;
    stage.heap_read();
    let at = frame.receiver_record(stage, owner, object, false, miss)?;
    let record_id = stage.and_imm(object, u64::from(u32::MAX));
    own_store(stage, at.record, record_id, id, true, slot, value, miss)
}

/// The VM's completion of the store of `value`: its own-field hit, through the bound slot
/// first where the plan says the entry bound one, or its adding entries.
#[inline(always)]
fn vm_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    join: StoreJoin,
    (owner, object): (Owner, S::Word),
    (atom, site): (u32, u16),
    (value, fact): (S::Word, Type),
    miss: S::Miss,
) -> Option<()> {
    match join {
        StoreJoin::Host => {
            stage.heap_write();
            frame.field_store_host(stage, object, atom, site, value, miss)
        }
        StoreJoin::Bound => {
            stage.heap_write();
            frame.field_store_bound(stage, owner, object, (atom, site), (value, fact), miss)
        }
        StoreJoin::Add => {
            stage.allocate(AllocKind::Storage);
            stage.heap_write();
            stage.call(CallKind::Guest);
            frame.field_add(stage, object, atom, site, value, miss)
        }
    }
}
