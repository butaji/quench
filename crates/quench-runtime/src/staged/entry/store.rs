//! The stores into a field cache entry's object record: a plain slot takes the value behind the
//! entry's receiver, holder and gate guards, and the backing a store writes into.

use super::super::StagedRecordSpace;
use super::super::object::{Form, exact_shape};
use super::super::slot_store::store_slot;
use super::*;
use crate::typed_ir::{Rep, Type};
#[cfg(stencil_build)]
use super::super::elements::from_values;
#[cfg(stencil_build)]
use crate::heap::ELEMENT_RUN_LEN_OFFSET;
use crate::staged::{ArenaStage};

/// Stores `value` at `slot` of the object record at `record`, whose shape the caller proved and
/// whose store gate (`Stage::store_gate`) admitted the write: a packed slot takes the value's
/// narrow form, a flat one the value (`store_slot`); `None` (leaving at `miss`) where its values are
/// not plain or a packed slot cannot hold the value, nothing written.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn plain_store<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    slot: S::Word,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let plain = plain_payload(stage, payload);
    stage.guard(plain, miss)?;
    // The slot is the entry's, read at run time: no shape's recorded type is known to the row, so the
    // value's fact is `Type::ANY` (the staged row's proof is the entry's, not the slot's type).
    store_slot(
        stage,
        record,
        payload,
        slot,
        Form::Either,
        Type::ANY,
        (value, Rep::Tagged),
        miss,
    )
}

/// Whether a store may write without the barrier's gate: an ungated store needs only the
/// immediate gate, a gated one the store barrier's (`Stage::store_gate`) for the object `id`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_open<S: Stage>(stage: &mut S, gated: bool, (id, value): (S::Word, S::Word)) -> S::Cond {
    if gated {
        stage.store_gate(StagedRecordSpace::Object, id, value)
    } else {
        stage.immediate_store_open()
    }
}

/// Guards that the record at `record` has the `shape` a store's proof named.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn proven_shape_matches<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    shape: S::Imm,
    miss: S::Miss,
) -> Option<()> {
    let exact = exact_shape(stage, record);
    let same = stage.eq_imm(exact, shape);
    stage.guard(same, miss)
}

/// A store of `value` through the own cache entry `offset` bytes into the table `entries`: the
/// record's shape is the entry's, the gate admits the write where it is `gated`, and the slot is
/// plain. A value the caller proved immediate and of the slot's observed type is not `gated`: it
/// needs no barrier log and widens no observation (`slot_store::gate_open`).
///
/// That proof names one shape, `proven`: the shape whose slot type the caller read. The entry is the
/// site's live primary entry, which the interpreter rewrites to the latest shape it resolved
/// (`Vm::record_field_cache`), so an ungated store also guards that the record is of the `proven`
/// shape: a slot of another shape may not admit the value, and an ungated write there would leave
/// its slot type unjoined (`ValueArena::note_slot_class`) under code that trusts it. A gated store
/// passes `None`: the gate is the barrier's alone (`Stage::store_gate`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn site_store<S: ArenaStage>(
    stage: &mut S,
    entries: S::Word,
    object: S::Word,
    offset: S::Imm,
    (value, gated, proven): (S::Word, bool, Option<S::Imm>),
    miss: S::Miss,
) -> Option<()> {
    BoundSites::bind_own(stage, entries, miss)?.own_store(
        object,
        offset,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, id, record, slot| {
            if let Some(shape) = proven {
                proven_shape_matches(stage, record, shape, miss)?;
            }
            let open = store_open(stage, gated, (id, value));
            stage.guard(open, miss)?;
            plain_store(stage, record, slot, value, miss)
        },
    )
}

/// A store of `value` through the cache entry `offset` bytes into the field cache table `entries`
/// of the object `object` names: where the entry is an own entry
/// for the record's exact shape, its values are plain and the store gate admits the write, the
/// value goes to the entry's slot (`plain_store`). `None` (leaving at `miss`) otherwise, or where
/// either table is absent or the word is no direct object, nothing written. Whether the program
/// may store in place at all (a specialized run, no method cache naming the field) is the
/// caller's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(stencil_build)]
pub(crate) fn entry_backing<S: Stage>(
    stage: &mut S,
    entry: S::Word,
    offset: S::Imm,
) -> (S::Word, S::Word) {
    let address = stage.add_imm(entry, offset);
    let values = stage.load_table(Region::LoopEntry.readonly(), address);
    let length = stage.load_u32(
        Region::Elements.mutable(),
        values,
        from_values(ELEMENT_RUN_LEN_OFFSET),
    );
    // The entry proved a wide backing; one the VM's store has since turned double in place
    // (`ArrayElements::replace_in_place`) flags its length word (`ENCODED_LEN`), and its words
    // are no `Value`s: the view then reads as empty, so every access leaves at its bounds test.
    let encoded = stage.ugt_imm(length, u64::from(!crate::heap::LEN_FLAGS_MASK));
    let empty = stage.constant(0);
    (values, stage.select(encoded, empty, length))
}
