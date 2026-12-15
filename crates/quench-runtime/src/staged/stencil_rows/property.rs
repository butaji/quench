//! The property rows of a stencil: a named read or store through the site the stencil's entry
//! holds (lookup, atom and site zero), run as the row's property step.

use super::super::property::property_step_of;
use super::super::{NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::typed_ir::Type;

/// `GetField` of `base` read into `destination` through the site's entry (lookup zero), run as its property step.
#[inline(always)]
pub(crate) fn step_field_read_of<const KIND: u16, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: FieldBase,
    destination: Register,
) -> Step<S::Word, F::Control> {
    property_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::GetField {
            base,
            lookup: FieldLookup::Site(0),
            destination,
        },
    )
}

/// `SetField` of `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[inline(always)]
pub(crate) fn step_field_set_of<const KIND: u16, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Option<Register>,
) -> Step<S::Word, F::Control> {
    property_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::SetField {
            value,
            base,
            atom: 0,
            site: 0,
            strict: false,
        },
    )
}

/// `FieldGetHost` of `object` read through the frame's site probe, run as its property step.
#[inline(always)]
pub(crate) fn step_host_read_of<const KIND: u16, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
) -> Step<S::Word, F::Control> {
    property_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::FieldGetHost {
            object,
            atom: 0,
            site: 0,
        },
    )
}

/// `StoreField` of the word `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[inline(always)]
pub(crate) fn step_host_store_of<const KIND: u16, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Option<Register>,
    value: S::Word,
) -> Step<S::Word, F::Control> {
    property_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::StoreField {
            base,
            value,
            fact: Type::ANY,
            atom: 0,
            site: 0,
        },
    )
}

/// The record of the direct object `bits` names in the table at `records`, which the entry proved a direct
/// object: its id masked and scaled into the table, no family test.
#[inline(always)]
fn known_record<S: super::super::Stage + crate::staged::ArenaStage>(stage: &mut S, bits: S::Word, records: S::Word) -> S::Word {
    let id = super::super::value::direct_object_id(stage, bits);
    super::super::object::object_record_at(stage, records, id)
}

/// The receiver proof row: `bits` names a direct object and the VM has an object table at `records`
/// (`object::direct_object_record`); else `miss`.
#[inline(always)]
pub(crate) fn step_receiver_proof_of<S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    (bits, records): (S::Word, S::Word),
    miss: S::Miss,
) -> Option<()> {
    super::super::object::direct_object_record(stage, bits, records, miss).map(|_| ())
}

/// The known get: the own slot of the receiver `bits` known to be a direct object (`ic::own_field`, the
/// entry's shape and slot its first two site holes); a shape that misses leaves at `miss`.
#[inline(always)]
pub(crate) fn step_known_get_of<S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    (bits, records): (S::Word, S::Word),
    miss: S::Miss,
) -> Option<S::Word> {
    let record = known_record(stage, bits, records);
    super::super::ic::own_field(stage, record, 0, 0, miss)
}

/// The known flat get: the arena slot of the receiver `bits` the entry proved of the exact shape in flat
/// form (`ic_flat::own_field_flat`), with no compare.
#[inline(always)]
pub(crate) fn step_known_get_flat_of<S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    (bits, records): (S::Word, S::Word),
) -> S::Word {
    let record = known_record(stage, bits, records);
    let shaped = super::super::Shaped::by_fact(record, super::super::ShapeFact::entry_guard());
    super::super::ic_flat::own_field_flat(stage, shaped, 0)
}

/// The known store of the Number `word` into the flat slot of the receiver `bits`: admitted by `specialized`
/// where the region's entry did not admit it (`store_admitted`), past the immediate store gate; an `INT` slot
/// holds it as an int32, a `FLAT` entry proved the shape and flat form (`proved_flat_store`), any other
/// compares the exact shape (`proved_known_store`).
#[inline(always)]
pub(crate) fn step_known_store_of<const INT: bool, const FLAT: bool, S: super::super::Stage + crate::staged::ArenaStage>(
    stage: &mut S,
    (bits, records): (S::Word, S::Word),
    specialized: Option<S::Word>,
    word: S::Word,
    miss: S::Miss,
) -> Option<()> {
    if let Some(specialized) = specialized {
        super::super::slot_store::store_admitted(stage, specialized, miss)?;
    }
    // A Number names no heap record, so it skips the store gate, unless old records keep counts.
    let open = stage.immediate_store_open();
    stage.guard(open, miss)?;
    let record = known_record(stage, bits, records);
    let rep = if INT {
        crate::typed_ir::Representation::Int32
    } else {
        crate::typed_ir::Representation::Tagged
    };
    if FLAT {
        super::super::slot_store::proved_flat_store(stage, record, 0, (word, rep));
    } else {
        super::super::slot_store::proved_known_store(stage, record, 0, 0, (word, rep), miss)?;
    }
    Some(())
}
