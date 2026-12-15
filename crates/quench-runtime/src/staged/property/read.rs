//! The readers `read_with` routes to, plan family by plan family: the record's own ops and slots,
//! the prototype and arm reads, the nested links, the frame's callouts; and `get_field`, which
//! reads a `GetField` site through its base and its plan.

use super::super::ic::{self, IcOp, Reached};
use super::super::object::{Form, object_record_at};
use super::super::{ShapeFact, Shaped, entry, sealed, value};
use super::owned::{guard_receiver_shape, own_slot, run_owned};
use super::{
    Arm, EntryKind, FieldPlan, Owner, PlanSource, PropertyFrame, PrototypeProof, ReadPlan,
    read_with,
};
use crate::bytecode::{FieldBase, FieldLookup};
use crate::staged::ArenaStage;
use crate::typed_ir::Representation;

/// The record of the direct object `object`; anything else leaves at `miss`.
#[inline(always)]
pub fn receiver<S: ArenaStage>(
    stage: &mut S,
    object: S::Word,
    miss: S::Miss,
) -> Option<Reached<S::Word, S::Cond>> {
    let direct = value::is_kind(stage, object, value::Kind::DirectObject);
    stage.guard(direct, miss)?;
    let id = stage.and_imm(object, u64::from(u32::MAX));
    Some(Reached::bare(object_record_at(stage, id)))
}

/// The base of a field access: the activation's bound `this`, or a register's tagged word;
/// a local or nested base is the tier's own.
#[inline(always)]
pub(in crate::staged) fn base_word<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: FieldBase,
    miss: S::Miss,
) -> Option<S::Word> {
    if base == FieldBase::THIS {
        return frame.field_this(stage, miss);
    }
    Some(frame.tagged(stage, base.register_index()?))
}

/// The prototype constants a polymorphic read's arms fold, each held under a code dependency.
#[inline(always)]
pub(super) fn hold_arms<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    plans: &[Arm<'_>],
    miss: S::Miss,
) -> Option<()> {
    for held in plans.iter().filter_map(|arm| arm.holds) {
        frame.hold_prototype(stage, held, miss)?;
    }
    Some(())
}

/// The arm the frame proved the receiver's shape for, read with the fact that proof holds.
#[inline(always)]
pub(super) fn proven_arm<S: ArenaStage>(
    stage: &mut S,
    arm: &Arm<'_>,
    (at, fact): (Reached<S::Word, S::Cond>, ShapeFact),
    miss: S::Miss,
) -> Option<S::Word> {
    let at = Reached {
        shaped: Some(Shaped::by_fact(at.record, fact)),
        ..at
    };
    ic::run(stage, arm.ops, at, miss)
}

/// The arms of a receiver whose shape the frame has not proved: the shape is read once, and the
/// arms test it.
#[inline(always)]
pub(super) fn arms_at<S: ArenaStage>(
    stage: &mut S,
    plans: &[Arm<'_>],
    mut at: Reached<S::Word, S::Cond>,
    direct: bool,
    miss: S::Miss,
) -> Option<S::Word> {
    // Direct objects maintain the inline bit in the same word as the shape.
    // Function records still require their own storage check.
    if direct && at.shape.is_none() {
        let word = *at
            .auxiliary
            .get_or_insert_with(|| super::super::object::aux_word(stage, at.record));
        at.inline.get_or_insert_with(|| {
            super::super::object::storage_form(
                stage,
                word,
                crate::heap::NATIVE_OBJECT_LAYOUT.inline_form,
            )
        });
    }
    at.shape = Some(ic::shape_word(stage, &at));
    arms(stage, plans, at, miss)
}

/// The plans that read the receiver's own record: its ops, its slot, its hinted ops, or a
/// prototype's constants held under its shape.
#[inline(always)]
pub(super) fn record_read<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    plan: FieldPlan<'_>,
    miss: S::Miss,
) -> Option<S::Word> {
    match plan {
        FieldPlan::Ops(ops) => ops_read(stage, frame, (owner, readable), object, ops, miss),
        FieldPlan::Own { layout, slot, form } => own_read(
            stage,
            frame,
            (owner, readable),
            object,
            (layout, slot, form),
            miss,
        ),
        FieldPlan::Inherited {
            shape,
            constants,
            proof,
        } => inherited(
            stage,
            frame,
            (owner, readable),
            object,
            (shape, constants, proof),
            miss,
        ),
        FieldPlan::Hinted { ops, entry } => {
            hinted_read(stage, frame, (owner, readable), object, ops, entry, miss)
        }
        FieldPlan::Entry(_)
        | FieldPlan::Arms(_)
        | FieldPlan::Readable(_)
        | FieldPlan::Probed { .. }
        | FieldPlan::Chain(_)
        | FieldPlan::Known
        | FieldPlan::Host { .. }
        | FieldPlan::Geometry { .. }
        | FieldPlan::Length
        | FieldPlan::Private { .. }
        | FieldPlan::Sealed(_) => None,
    }
}

/// The plans that read through a nested plan or a chain of links.
#[inline(always)]
pub(super) fn nested_read<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    plan: FieldPlan<'_>,
    miss: S::Miss,
) -> Option<S::Word> {
    match plan {
        FieldPlan::Readable(inner) => {
            read_nested(stage, frame, (owner, true), object, *inner, miss)
        }
        FieldPlan::Probed { fast, atom, site } => frame.probed(
            stage,
            owner,
            object,
            (atom, site),
            miss,
            #[inline(always)]
            |stage, frame, miss| read_nested(stage, frame, (owner, readable), object, *fast, miss),
        ),
        FieldPlan::Chain(links) => chain(stage, frame, (owner, readable), object, links, miss),
        FieldPlan::Ops(_)
        | FieldPlan::Own { .. }
        | FieldPlan::Entry(_)
        | FieldPlan::Hinted { .. }
        | FieldPlan::Arms(_)
        | FieldPlan::Inherited { .. }
        | FieldPlan::Known
        | FieldPlan::Host { .. }
        | FieldPlan::Geometry { .. }
        | FieldPlan::Length
        | FieldPlan::Private { .. }
        | FieldPlan::Sealed(_) => None,
    }
}

/// The plans the frame answers by a callout of its VM: a proved value, a host read, a geometry,
/// a length, an entry lookup, a private name, a sealed record's place.
#[inline(always)]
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
        FieldPlan::Host { atom, site } => frame.field_probe(stage, owner, object, atom, site, miss),
        FieldPlan::Geometry { atom } => frame.geometry_read(stage, object, atom, miss),
        FieldPlan::Length => frame.length_read(stage, object, miss),
        FieldPlan::Entry(kind) => frame.field_entry(stage, owner, object, kind, miss),
        FieldPlan::Private { atom } => frame.private_field(stage, object, atom, miss),
        FieldPlan::Sealed(place) => Some(sealed::read(stage, object, place)),
        FieldPlan::Ops(_)
        | FieldPlan::Own { .. }
        | FieldPlan::Hinted { .. }
        | FieldPlan::Arms(_)
        | FieldPlan::Inherited { .. }
        | FieldPlan::Readable(_)
        | FieldPlan::Probed { .. }
        | FieldPlan::Chain(_) => None,
    }
}

/// `read_with` of a plan nested in another (`Readable`, `Probed`, a `Chain` link): the one
/// out-of-line entry of the recursion.
fn read_nested<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    owner: (Owner, bool),
    object: S::Word,
    plan: FieldPlan<'_>,
    miss: S::Miss,
) -> Option<S::Word> {
    read_with(stage, frame, owner, object, plan, miss)
}

/// The first of `plans` whose shape set holds the record's shape reads it; the last is the guard
/// of the whole. The member test is the arm's shape guard (`Shaped`): its shapes share the slots
/// it reads.
#[inline(always)]
fn arms<S: ArenaStage>(
    stage: &mut S,
    plans: &[Arm<'_>],
    at: Reached<S::Word, S::Cond>,
    miss: S::Miss,
) -> Option<S::Word> {
    let (arm, rest) = plans.split_first()?;
    let hit = |stage: &mut S| {
        let shaped = Reached {
            shaped: Some(Shaped::of_guard(at.record)),
            ..at
        };
        ic::run(stage, arm.ops, shaped, miss)
    };
    let exact = ic::shape_word(stage, &at);
    let member = stage.shape_in_site(exact, arm.shapes);
    if rest.is_empty() {
        stage.guard(member, miss)?;
        return hit(stage);
    }
    stage.choose_leaving(
        member,
        hit,
        #[inline(always)]
        |stage| arms(stage, rest, at, miss),
    )
}

/// `ops` over the receiver's record, which is the read of a record-held plan.
#[inline(always)]
pub(crate) fn ops_read<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    ops: &[IcOp<'_>],
    miss: S::Miss,
) -> Option<S::Word> {
    let at = frame.receiver_record(stage, owner, object, readable, miss)?;
    run_owned(stage, frame, (owner, !readable), ops, at, miss)
}

/// The own slot of `layout` and `slot` in the receiver's record.
#[inline(always)]
fn own_read<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    (layout, slot, form): (u32, u16, Option<u32>),
    miss: S::Miss,
) -> Option<S::Word> {
    let at = frame.receiver_record(stage, owner, object, readable, miss)?;
    own_slot(
        stage,
        frame,
        (owner, !readable),
        &at,
        (layout, slot, form),
        miss,
    )
}

/// `ops` over the receiver's record, where they miss the VM's entry lookup of `entry`.
#[inline(always)]
fn hinted_read<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    ops: &[IcOp<'_>],
    entry: EntryKind,
    miss: S::Miss,
) -> Option<S::Word> {
    frame.entried(
        stage,
        owner,
        object,
        entry,
        miss,
        #[inline(always)]
        |stage, frame, miss| ops_read(stage, frame, (owner, readable), object, ops, miss),
    )
}

/// A prototype-held read (`FieldPlan::Inherited`) of `owner`'s `object`: the receiver's exact
/// shape and the holder its proof names, then the constant the holder held.
#[inline(always)]
pub(crate) fn inherited<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, readable): (Owner, bool),
    object: S::Word,
    (shape, constants, proof): (u32, &[(u32, u64)], PrototypeProof),
    miss: S::Miss,
) -> Option<S::Word> {
    let at = frame.receiver_record(stage, owner, object, readable, miss)?;
    match proof {
        PrototypeProof::Watched { holder } => {
            let shaped = guard_receiver_shape(stage, frame, (owner, !readable), &at, shape, miss)?;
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
#[inline(always)]
fn linked_constant<S: ArenaStage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    (shape, expected_link): (u32, u32),
    constants: &[(u32, u64)],
    miss: S::Miss,
) -> Option<S::Word> {
    let &[(_, value)] = constants else {
        return None;
    };
    entry::shape_link_matches(
        stage,
        at.record,
        (u64::from(shape), u64::from(expected_link)),
        miss,
    )
    .map(|linked| entry::held_constant(stage, linked, value))
}

/// A nested lookup: each link reads from the previous link's value, the first from `owner`'s
/// object and the rest from objects no register names.
#[inline(always)]
fn chain<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    first: (Owner, bool),
    base: S::Word,
    links: &[FieldPlan<'_>],
    miss: S::Miss,
) -> Option<S::Word> {
    let mut object = base;
    let mut from = first;
    for link in links {
        object = read_nested(stage, frame, from, object, *link, miss)?;
        from = (Owner::Temporary, true);
    }
    Some(object)
}

/// One own hop of a nested read: `object`'s record, under `guard`, its `slot` in `form`.
#[inline(always)]
fn nested_hop<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
    (guard, slot, form): (IcOp<'static>, u16, Form),
    miss: S::Miss,
) -> Option<S::Word> {
    let at = frame.receiver_record(stage, Owner::Temporary, object, false, miss)?;
    let ops = [
        guard,
        IcOp::LoadSlot {
            slot,
            form,
            storage_len: usize::from(slot) + 1,
            rep: Representation::Tagged,
        },
    ];
    ic::run(stage, &ops, at, miss)
}

/// `GetField`: `base`'s value, as the loop's entry or the record of an OSR region already
/// holds it, else read through `lookup`'s plan.
#[inline(always)]
pub(in crate::staged) fn get_field<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: FieldBase,
    lookup: FieldLookup,
    miss: S::Miss,
) -> Option<S::Word> {
    if let Some(word) = frame.hoisted(stage, lookup) {
        return Some(word);
    }
    if let Some(word) = frame.entry_field(stage, lookup) {
        return Some(word);
    }
    // An entry or hoisted value above needs no site plan.
    if const { F::Plans::ALWAYS_EMPTY } {
        return None;
    }
    if base.0 == FieldBase::NESTED {
        return nested_field(stage, frame, miss);
    }
    // A local base is read through the frame's local (`PropertyFrame::local_base`), which keeps no
    // proof of its object, as a temporary's.
    let local = base.local_index();
    let owner = match local {
        Some(_) => Owner::Temporary,
        None => Owner::of(base)?,
    };
    let plans = frame.plans();
    let plan = plans.field_plan(lookup)?;
    let object = match local {
        Some(slot) => frame.local_base(stage, slot, miss)?,
        None => base_word(stage, frame, base, miss)?,
    };
    plan.read(stage, frame, owner, object, miss)
}

/// The two own hops of a nested lookup `a.b.c`. Its base is the site's, which the frame names;
/// its links keep no proof. The two hops are written out, not looped, so each hop's guard
/// folds to its own compare.
#[inline(always)]
fn nested_field<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    miss: S::Miss,
) -> Option<S::Word> {
    let [first, second] = frame.plans().nested_hops()?;
    let base = frame.nested_base(stage, miss)?;
    let middle = nested_hop(stage, frame, base, first, miss)?;
    nested_hop(stage, frame, middle, second, miss)
}

impl ReadPlan for FieldPlan<'_> {
    #[inline(always)]
    fn read<S: ArenaStage, F: PropertyFrame<S>>(
        self,
        stage: &mut S,
        frame: &mut F,
        owner: Owner,
        object: S::Word,
        miss: S::Miss,
    ) -> Option<S::Word> {
        match self {
            FieldPlan::Ops(ops) => ops_read(stage, frame, (owner, false), object, ops, miss),
            FieldPlan::Own { layout, slot, form } => own_read(
                stage,
                frame,
                (owner, false),
                object,
                (layout, slot, form),
                miss,
            ),
            FieldPlan::Hinted { ops, entry } => {
                hinted_read(stage, frame, (owner, false), object, ops, entry, miss)
            }
            FieldPlan::Entry(kind) => frame.field_entry(stage, owner, object, kind, miss),
            FieldPlan::Known
            | FieldPlan::Host { .. }
            | FieldPlan::Geometry { .. }
            | FieldPlan::Length
            | FieldPlan::Private { .. }
            | FieldPlan::Sealed(_) => callout_read(stage, frame, owner, object, self, miss),
            _ => compound_plan_read(stage, frame, owner, object, self, miss),
        }
    }
}

/// Compound and prototype-chain plans used by compiled tiers (`Arms`, `Inherited`, `Readable`,
/// `Probed`, `Chain`); kept out of line in concrete handlers so lane rows do not inline them.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
fn compound_plan_read<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    owner: Owner,
    object: S::Word,
    plan: FieldPlan<'_>,
    miss: S::Miss,
) -> Option<S::Word> {
    read_with(stage, frame, (owner, false), object, plan, miss)
}

#[cfg(all(test, not(stencil_build)))]
#[test]
fn direct_arms_share_the_shape_load_with_the_slot_form() {
    use crate::staged::{Stage, trace::Trace};
    let ops = [IcOp::LoadSlot {
        slot: 0,
        form: Form::Either,
        storage_len: 1,
        rep: Representation::Tagged,
    }];
    let plans = [Arm {
        shapes: &[1, 2],
        ops: &ops,
        holds: None,
    }];
    let trace = |direct| {
        let mut stage = Trace::default();
        let record = stage.constant(0);
        arms_at(&mut stage, &plans, Reached::bare(record), direct, ()).unwrap();
        stage
    };
    let direct = trace(true);
    let readable = trace(false);
    assert_eq!(direct.holes, readable.holes);
    let loads = |trace: &Trace| {
        trace
            .ops
            .iter()
            .filter(|op| op.contains("load_u32"))
            .count()
    };
    // The layout id and its metadata word no longer need a second lookup.
    assert_eq!(loads(&direct) + 2, loads(&readable));
}
