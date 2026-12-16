//! The property rows of a stencil: a named read or store through the site the stencil's entry
//! holds (lookup, atom and site zero), run as the row's property step.

use crate::bytecode::Atom;
use crate::staged::op_kind::kind_types::{FieldGetHostFields, GetFieldFields, SetFieldFields, StoreFieldFields};
use super::super::property;
use super::super::{NumericFrame, NumericStage, Step};
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::typed_ir::Type;

/// `GetField` of `base` read into `destination` through the site's entry (lookup zero), run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_field_read_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: FieldBase,
    destination: Register,
) -> Step<S::Word, F::Control> {
    property::get_step(
        stage,
        frame,
        GetFieldFields {
            base,
            lookup: FieldLookup::Site(0),
            destination,
        },
        frame.miss(),
    )
}

/// `SetField` of `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_field_set_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Option<Register>,
) -> Step<S::Word, F::Control> {
    property::set_step(
        stage,
        frame,
        SetFieldFields {
            value,
            base,
            atom: Atom::from_raw(0),
            site: 0,
            strict: false,
        },
        frame.miss(),
    )
    .map_or(Step::Unresolved, Step::Value)
}

/// `FieldGetHost` of `object` read through the frame's site probe, run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_host_read_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
) -> Step<S::Word, F::Control> {
    property::host_get_step(
        stage,
        frame,
        FieldGetHostFields {
            object,
            atom: Atom::from_raw(0),
            site: 0,
        },
        frame.miss(),
    )
    .map_or(Step::Unresolved, Step::Value)
}

/// `StoreField` of the word `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_host_store_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    value: S::Word,
) -> Step<S::Word, F::Control> {
    property::store_step(
        stage,
        frame,
        StoreFieldFields {
            base,
            value,
            fact: Type::ANY,
            atom: Atom::from_raw(0),
            site: 0,
        },
        frame.miss(),
    )
    .map_or(Step::Unresolved, Step::Value)
}

/// The record of the direct object `bits` names, which the entry proved a direct object: its id masked and
/// scaled into the object records, no family test.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn known_record<S: super::super::Stage + crate::staged::ArenaStage>(stage: &mut S, bits: S::Word) -> S::Word {
    let id = super::super::value::direct_object_id(stage, bits);
    super::super::object::object_record_at(stage, id)
}

/// The receiver proof row: `bits` names a direct object (`object::direct_object_record`); else `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_receiver_proof_of<S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    bits: S::Word,
    miss: S::Miss,
) -> Option<()> {
    super::super::object::direct_object_record(stage, bits, miss).map(|_| ())
}

/// The known get: the own slot of the receiver `bits` known to be a direct object (`ic::own_field`, the
/// entry's shape and slot its first two site holes); a shape that misses leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_known_get_of<S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    bits: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let record = known_record(stage, bits);
    super::super::ic::own_field(stage, record, quench_edge::ShapeId::from_raw(0), 0, miss)
}

/// The known flat get: the arena slot of the receiver `bits` the entry proved of the exact shape in flat
/// form (`ic_flat::own_field_flat`), with no compare.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_known_get_flat_of<S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    bits: S::Word,
) -> S::Word {
    let record = known_record(stage, bits);
    let shaped = super::super::proof::shape_entry_guard(record);
    super::super::ic_flat::own_field_flat(stage, shaped, 0)
}

/// The known store of `word`, of type `fact`, into the flat slot of the receiver `bits`: admitted by `specialized`
/// where the region's entry did not admit it (`store_admitted`), past the store gate for `fact` (`slot_store::gate_open`:
/// the immediate gate for a Number, the barrier's for any other word); an `INT` slot holds it as an int32, a `FLAT` entry
/// proved the shape and flat form (`proved_flat_store`), any other compares the exact shape (`proved_known_store`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_known_store_of<const INT: bool, const FLAT: bool, S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    bits: S::Word,
    specialized: Option<S::Word>,
    (word, fact): (S::Word, crate::typed_ir::Type),
    miss: S::Miss,
) -> Option<()> {
    if let Some(specialized) = specialized {
        super::super::slot_store::store_admitted(stage, specialized, miss)?;
    }
    let id = super::super::value::direct_object_id(stage, bits);
    super::super::slot_store::gate_open(stage, id, (word, fact), miss)?;
    let record = super::super::object::object_record_at(stage, id);
    let rep = if INT {
        crate::typed_ir::Rep::Int32
    } else {
        crate::typed_ir::Rep::Tagged
    };
    if FLAT {
        super::super::slot_store::proved_flat_store(stage, record, 0, (word, rep));
        Some(())
    } else {
        known_shape_store(stage, record, word, rep, miss)
    }
}

/// The known store into a receiver whose exact shape is not proved flat: it compares the shape
/// (`proved_known_store`) and stores the Number there.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn known_shape_store<S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    record: S::Word,
    word: S::Word,
    rep: crate::typed_ir::Rep,
    miss: S::Miss,
) -> Option<()> {
    super::super::slot_store::proved_known_store(stage, record, quench_edge::ShapeId::from_raw(0), 0, (word, rep), miss)?;
    Some(())
}
