//! The named store as a staged row: the plan a site proved decides whether the value goes to
//! an own slot in place (by the first arm whose shape the receiver has), through the slot a
//! loop's entry projected, or to the VM, and which of the VM's entries completes what no arm
//! takes (its own-field hit, through the bound slot first, or its adding entries).

use super::Stage;
use super::property::{
    Owner, PlanSource, PropertyFrame, StoreArm, StoreJoin, StorePlan, base_word,
};
use super::store::{own_store, slot_holds, uncallable};
use crate::bytecode::{FieldBase, Register};
use crate::typed_ir::Type;

#[path = "property_write/arm_stores.rs"]
mod arm_stores;

/// A stored value: its tagged word (`None` where no arm needs it before the VM's completion,
/// which reads it from the register), its type, and its binary64 word where the frame holds one.
type Stored<W> = (Option<W>, Type, Option<W>);

/// The operands of one named store: the receiver register (`None` for `this`), the atom and site,
/// the value's source, and the miss edge a failed guard leaves at.
type Operands<W, M> = (Option<Register>, (u32, u16), Source<W>, M);

/// `base.atom = value` through cache site `site`: the stored word, or a leave at `miss`.
/// `base` is a register, or the bound `this` for `None`; the `value` register is read tagged,
/// with the fact the frame proved of its type. Where every arm stores into raw doubles, the
/// register's binary64 word goes in as it is and only the VM's completion boxes it: the word
/// answered is then that binary64 word.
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
    let (raw, tagged) = match frame.plans().store_plan(site) {
        Some(StorePlan::Own {
            raw_double, tagged, ..
        }) => (raw_double, tagged),
        Some(StorePlan::Entry) if frame.entry_slot_raw() => (true, false),
        _ => (false, true),
    };
    store_register(
        stage,
        frame,
        base,
        (value, fact),
        (raw, tagged),
        (atom, site),
        miss,
    )
}

/// The store of register `value`, of type `fact`: its binary64 word where `raw` says an arm takes one
/// (the frame's Number view of it), and the tagged word where `tagged` says an arm needs it.
#[inline(always)]
fn store_register<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    (value, fact): (Register, Type),
    (raw, tagged): (bool, bool),
    (atom, site): (u32, u16),
    miss: S::Miss,
) -> Option<S::Word> {
    let number = raw
        .then(|| frame.stored_number(stage, value, miss))
        .flatten();
    let (stored, source) = match number {
        Some(number) if !tagged => ((None, fact, Some(number)), Source::Register(value, number)),
        _ => {
            let tagged = frame.tagged(stage, value);
            ((Some(tagged), fact, number), value_source(tagged))
        }
    };
    store_value(stage, frame, base, stored, source, (atom, site), miss)
}

/// The store of `value` to its place of the sealed record `base` (or `this`) names: the value's word in
/// the place's representation (a binary64 place takes the Number word, `PropertyFrame::stored_number`).
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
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
        super::sealed::Held::Int32 | super::sealed::Held::Word | super::sealed::Held::Byte => {
            frame.read(stage, value)
        }
    };
    super::sealed::write(stage, record, place, word);
    Some(word)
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
    store_value(
        stage,
        frame,
        base,
        (Some(value), fact, None),
        value_source(value),
        (atom, site),
        miss,
    )
}

/// Where the VM's completion takes the tagged word: the word itself, or the register (whose
/// binary64 word the in-place arms stored), read on that path alone.
#[derive(Clone, Copy)]
enum Source<W> {
    Word(W),
    Register(Register, W),
}

#[inline(always)]
fn value_source<W>(word: W) -> Source<W> {
    Source::Word(word)
}

impl<W: Copy> Source<W> {
    /// The word the store answers: the tagged word, or the stored binary64 word.
    #[inline(always)]
    fn answer(self) -> W {
        match self {
            Self::Word(word) | Self::Register(_, word) => word,
        }
    }

    #[inline(always)]
    fn tagged<S: Stage<Word = W>, F: PropertyFrame<S>>(self, stage: &mut S, frame: &mut F) -> W {
        match self {
            Self::Word(word) => word,
            Self::Register(register, _) => frame.tagged(stage, register),
        }
    }
}

/// The store of `stored` through `site`'s plan: in place by its arms, else by the VM's completion,
/// which reads the tagged word from `source`.
#[inline(always)]
fn store_value<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    stored: Stored<S::Word>,
    source: Source<S::Word>,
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
        StorePlan::Entry => entry_store(stage, frame, ctx, stored),
        StorePlan::Own { arms, join, .. } => arms_store(stage, frame, ctx, (arms, join), stored),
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
        StorePlan::Add => join_store(stage, frame, ctx, StoreJoin::Add, stored),
        StorePlan::Host => join_store(stage, frame, ctx, StoreJoin::Host, stored),
        StorePlan::Bound => join_store(stage, frame, ctx, StoreJoin::Bound, stored),
        // A sealed store names its register (`set_field`); a word no register names has no sealed place here.
        StorePlan::Sealed(_) => None,
        StorePlan::Folded => Some(stage.constant(0)),
    }
}

/// A direct VM completion store (`Add`, `Host`, `Bound`) with no in-place arms.
#[inline(always)]
fn join_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, (atom, site), source, miss): Operands<S::Word, S::Miss>,
    join: StoreJoin,
    (_, fact, _): Stored<S::Word>,
) -> Option<S::Word> {
    let at = receiver_at(stage, frame, base, miss)?;
    let value = source.tagged(stage, frame);
    vm_store(stage, frame, join, at, (atom, site), (value, fact), miss)?;
    Some(source.answer())
}

/// The store through the slot a loop's entry projected (`StorePlan::Entry`): a raw-double slot takes
/// the binary64 word, any other the tagged word the VM's completion reads.
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn entry_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (_, (_, site), source, miss): Operands<S::Word, S::Miss>,
    (_, _, number): Stored<S::Word>,
) -> Option<S::Word> {
    // A raw-double slot takes the binary64 word; a frame with no view of it leaves.
    if frame.entry_slot_raw() {
        let number = number.or_else(
            #[inline(always)]
            || leave(stage, miss),
        )?;
        return frame
            .entry_slot_store(stage, site, number, miss)
            .map(|()| number);
    }
    let value = source.tagged(stage, frame);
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
    (value, fact, _): Stored<S::Word>,
) -> Option<S::Word> {
    let at = receiver_at(stage, frame, base, miss)?;
    frame.stored(
        stage,
        at.0,
        miss,
        #[inline(always)]
        |stage, frame, miss| layout_store(stage, frame, at, (id, slot), value?, miss),
        #[inline(always)]
        move |stage: &mut S, frame: &mut F, miss: S::Miss| {
            let value = source.tagged(stage, frame);
            vm_store(stage, frame, join, at, (atom, site), (value, fact), miss)
        },
    )?;
    Some(source.answer())
}

/// The store of a hinted site (`StorePlan::Hinted`): the record's own hint stores in place, and a
/// refusal leaves to the VM's own-field store.
#[inline(always)]
fn hinted_store_answer<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, (atom, site), source, miss): Operands<S::Word, S::Miss>,
    (id, slot, narrow, join): (u32, u16, bool, StoreJoin),
    (_, fact, _): Stored<S::Word>,
) -> Option<S::Word> {
    let at = receiver_at(stage, frame, base, miss)?;
    let tagged = source.tagged(stage, frame);
    if frame
        .field_store_hinted(stage, at.1, atom, site, tagged, (id, slot), narrow)
        .is_none()
    {
        vm_store(stage, frame, join, at, (atom, site), (tagged, fact), miss)?;
    }
    Some(source.answer())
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
    let tagged = source.tagged(stage, frame);
    frame.field_store_polymorphic(stage, at.1, atom, site, tagged, (id, slot))?;
    Some(source.answer())
}

/// The store through the arms of a plan (`join` where none holds): the in-place arms of the
/// receiver's shape, else the VM's completion.
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn arms_store<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, (atom, site), source, miss): Operands<S::Word, S::Miss>,
    (arms, join): (&[StoreArm], StoreJoin),
    (value, fact, number): Stored<S::Word>,
) -> Option<S::Word> {
    let at = receiver_at(stage, frame, base, miss)?;
    let slow = #[inline(always)]
    move |stage: &mut S, frame: &mut F, miss: S::Miss| {
        let value = source.tagged(stage, frame);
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
            |stage, frame, miss| {
                arm_stores::in_place(stage, frame, at, arms, (value, fact, number), miss)
            },
            slow,
        )?;
    }
    Some(source.answer())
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
        let old = stage.load_u64(super::region::Region::ObjectSlots.mutable(), address, 0);
        let (fresh, kept) = (uncallable(stage, value), uncallable(stage, old));
        let quiet = stage.all(fresh, kept);
        let admitted = stage.any(named, quiet);
        stage.guard(admitted, miss)?;
    }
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

/// The leave of a path that takes no word: a guard no word meets, so the path goes to `miss`.
#[inline(always)]
fn leave<S: Stage>(stage: &mut S, miss: S::Miss) -> Option<S::Word> {
    let zero = stage.constant(0);
    let never = stage.ne_imm(zero, 0u32);
    stage.guard(never, miss).map(|()| zero)
}

/// The in-place store of `value` to `owner`'s `object` of layout `id` (`StorePlan::Layout`):
/// the method-cache admission, the receiver's record, then the hinted own store, whose layout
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
        StoreJoin::Host => frame.field_store_host(stage, object, atom, site, value, miss),
        StoreJoin::Bound => {
            frame.field_store_bound(stage, owner, object, (atom, site), (value, fact), miss)
        }
        StoreJoin::Add => frame.field_add(stage, object, atom, site, value, miss),
    }
}
