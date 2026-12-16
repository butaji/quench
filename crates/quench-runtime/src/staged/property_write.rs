//! The named store as a staged row: the plan a site proved decides whether the value goes to
//! an own slot in place (by the first arm whose shape the receiver has), through the slot a
//! loop's entry projected, or to the VM, and which of the VM's entries completes what no arm
//! takes (its own-field hit, through the bound slot first, or its adding entries).

use crate::staged::ArenaStage;
use super::optic::Lens;
use crate::staged::{AllocKind, CallKind};
use super::Stage;
use super::property::{
    Owner, PlanSource, PropertyFrame, StoreArm, StoreJoin, StorePlan, base_word,
};
use quench_facts::held::{StoredProof, StoredValue};
use super::store::{own_store, slot_holds};
use crate::bytecode::{Atom, FieldBase, Register};
use crate::typed_ir::Type;

#[path = "property_write/arm_stores.rs"]
mod arm_stores;

/// A stored value: its tagged word and its type.
type Stored<W> = (W, Type);

/// The operands of one named store: the receiver register (`None` for `this`), the atom and site,
/// the value's tagged word, and the miss edge a failed guard leaves at.
type Operands<W, M> = (Option<Register>, (Atom, u16), W, M);

/// `base.atom = value` through cache site `site`: the stored word, or a leave at `miss`.
/// `base` is a register, or the bound `this` for `None`; the `value` register is read tagged,
/// with the fact the frame proved of its type.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn set_field<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base): (Register, Option<Register>),
    (atom, site): (Atom, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    let plans = frame.plans();
    let plan = plans.store_plan(site);
    match plan {
        Some(StorePlan::Sealed(place)) => {
            let proof = plans.stored_proof(site)?;
            return sealed_store(stage, frame, (value, base), (place, proof), miss);
        }
        Some(StorePlan::Folded) => return Some(stage.constant(0)),
        Some(StorePlan::Variable) => {
            let proof = plans.stored_proof(site)?;
            frame.variable_store(stage, value, proof)?;
            return Some(stage.constant(0));
        }
        _ => {}
    }
    let fact = frame.value_fact(value);
    let tagged = frame.tagged(stage, value);
    // Preserve the frame's reads even when the host must perform the store.
    store_planned(stage, frame, (base, (atom, site), miss), (tagged, fact), plan?)
}

/// `base.atom = value` of a word no register names, of type `fact`: the word, or a leave at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn store_word<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    (value, fact): (S::Word, Type),
    (atom, site): (Atom, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    let plans = frame.plans();
    let plan = plans.store_plan(site)?;
    store_planned(stage, frame, (base, (atom, site), miss), (value, fact), plan)
}

/// The store of `value` to its place of the sealed record `base` (or `this`) names: the value's word in
/// the place's representation (a binary64 place takes the Number word, `PropertyFrame::stored_number`), with
/// the proof its lifetime carries (`StoredProof`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
fn sealed_store<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base): (Register, Option<Register>),
    (place, proof): (super::sealed::Place, StoredProof),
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
    place.field_lens().put(stage, record, StoredValue::with(word, proof));
    Some(word)
}

/// The join of a store that holds no arms: the add, host and bound stores.
fn armless_join(plan: StorePlan<'_>) -> StoreJoin {
    match plan {
        StorePlan::Add => StoreJoin::Add,
        StorePlan::Host => StoreJoin::Host,
        StorePlan::Bound => StoreJoin::Bound,
        _ => unreachable!("only an armless store has no arms"),
    }
}

/// A populated literal's field store into the record its allocation just made: `record` is the register the record word
/// was written to, `value` the register the literal holds the field's value in. The place and proof are the solve's.
pub fn literal_field<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (record, value): (Register, Register),
    (place, proof): (super::sealed::Place, StoredProof),
    miss: S::Miss,
) -> Option<S::Word> {
    sealed_store(stage, frame, (value, Some(record)), (place, proof), miss)
}

/// Each plan's route. The host completion reads the same word that an
/// in-place arm stores, irrespective of whether a register names it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_planned<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, site, miss): (Option<Register>, (Atom, u16), S::Miss),
    stored: Stored<S::Word>,
    plan: StorePlan<'_>,
) -> Option<S::Word> {
    if const { F::Plans::ALWAYS_EMPTY } {
        return None;
    }
    let ctx = (base, site, stored.0, miss);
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
        StorePlan::Add | StorePlan::Host | StorePlan::Bound => {
            arms_store(stage, frame, ctx, (&[][..], armless_join(plan)), stored)
        }
        // A sealed store names its register (`set_field`); a word no register names has no sealed place here.
        StorePlan::Sealed(_) | StorePlan::Variable => None,
        StorePlan::Folded => Some(stage.constant(0)),
    }
}

/// The store through the slot a loop's entry projected (`StorePlan::Entry`): the VM's completion
/// reads the tagged word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn entry_store<S: ArenaStage, F: PropertyFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn layout_store_answer<S: ArenaStage, F: PropertyFrame<S>>(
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
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, frame, miss| layout_store(stage, frame, at, (id, slot), value, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        move |stage: &mut S, frame: &mut F, miss: S::Miss| {
            let value = source;
            vm_store(stage, frame, join, at, (atom, site), (value, fact), miss)
        },
    )?;
    Some(source)
}

/// The store of a hinted site (`StorePlan::Hinted`): the record's own hint stores in place, and a
/// refusal leaves to the VM's own-field store.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn hinted_store_answer<S: ArenaStage, F: PropertyFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn polymorphic_store_answer<S: ArenaStage, F: PropertyFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn cell_store_answer<S: ArenaStage, F: PropertyFrame<S>>(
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
        (quench_edge::LayoutId::from_raw(id), slot),
        source,
        miss,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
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
fn arms_store<S: ArenaStage, F: PropertyFrame<S>>(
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
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage, frame, miss| arm_stores::in_place(stage, frame, at, arms, (value, fact), miss),
            slow,
        )?;
    }
    Some(source)
}

/// The owner and word of the receiver a store addresses: `this`, or the register `base` names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn receiver_at<S: ArenaStage, F: PropertyFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
        crate::typed_ir::Rep::Tagged,
    );
    Some(())
}

/// The in-place store of `value` to `owner`'s `object` of layout `id` (`StorePlan::Layout`):
/// the run's admission, the receiver's record, then the hinted own store, whose layout
/// compare is the whole shape and form proof.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn layout_store<S: ArenaStage, F: PropertyFrame<S>>(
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
    own_store(stage, at.record, record_id, super::slot_store::StoreGuard::Layout(quench_edge::LayoutId::from_raw(id)), slot, (value, Type::ANY), miss)
}

/// The VM's completion of the store of `value`: its own-field hit, through the bound slot
/// first where the plan says the entry bound one, or its adding entries.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn vm_store<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    join: StoreJoin,
    (owner, object): (Owner, S::Word),
    (atom, site): (Atom, u16),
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
