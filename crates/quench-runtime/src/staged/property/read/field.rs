//! `GetField` reads: the site's base and its plan, the two-hop nested lookup, and the
//! `ReadPlan` dispatch that routes each plan to its reader.

use super::super::{FieldPlan, Owner, PlanSource, PropertyFrame, ReadPlan, read_with};
use super::{base_word, callout_read, hinted_read, nested_hop, own_read, ops_read};
use crate::bytecode::{FieldBase, FieldLookup};
use crate::staged::{ArenaStage, CallKind};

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
            FieldPlan::Entry(kind) => {
                stage.heap_read();
                stage.call(CallKind::Guest);
                frame.field_entry(stage, owner, object, kind, miss)
            }
            fieldplan_leaves!() => callout_read(stage, frame, owner, object, self, miss),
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
