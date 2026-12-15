//! The inline-cache rows: a property read or store whose site observed the receiver's shape,
//! as the shared staged IC (`staged/ic.rs`, `staged/slot_store.rs`) run on `StencilStage`. One
//! row is one cache entry; a site of several entries is a chain of rows (`CHAINED`).
//!
//! Holes. A get: 0 is the destination frame offset with the receiver's above it (`SITE_OBJECT_AT`),
//! 1 the upper-word table a packed reference decodes through, then the
//! entry's operands in the order the staged ops name them: the receiver shape (2) and the slot's
//! byte offset (3); a prototype-held read (`IC_GET_HOLDER_ROW`) names the holder's shape between
//! them (2, 3 and the slot offset 4). A store: 0 is the receiver's frame offset, 1 the value
//! (any Number place), then the atom (2), the shape (3) and the slot's byte offset (4). The shape
//! ids and slot offsets are values the stitcher patches from the site's IC record
//! (`base_rows::get_entry_holes`); nothing is read from the record at run time.
//!
//! Outcomes. A hit continues at `HOLE_NEXT`, or at `HOLE_TAKEN` where the row is `CHAINED`: the
//! stitcher points it past the rest of the site's chain. A miss of a `CHAINED` row falls to
//! `HOLE_NEXT`, the site's next entry; the last entry's miss, and a destination that cannot hold
//! the value, leave through exit 0 with nothing written, so the interpreter runs the
//! instruction. Receiver proofs (a direct object, the record table present) are per-execution
//! facts, proved once per row.
//!
//! Expected code of a flat own get on a frame destination: load the receiver word, test its
//! family, mask the id, scale it and add the record table base, compare the record's exact shape
//! with the patched shape (`jne` miss), load the payload word and test the extras tag and the
//! inline flag, load the arena base through the allocator header, load `[base + run + slot]`
//! and store it to the destination: about 25 instructions, four of them branches, no call.
//!
//! Re-patching (not implemented). The shape and slot offset are the only operands that change
//! when a later execution observes another receiver shape at an entry that missed, and each is
//! one 32-bit field (`Imm32`) of the copied code. A site's miss helper would write the new pair
//! through the code heap's write view (`vm/code_heap/views.rs`) into the entry's fields, found
//! from the same relocation table the stitcher patched them from, then re-run the instruction;
//! the code stays valid because the shape dependency (`OsrFacts::shape_dependencies`) already
//! covers every id a patch names. The entry's holes would move from `Planned::holes` into a
//! per-row record of field offsets for this, which the stitcher keeps beside the code.

use crate::bytecode::FieldBase;
use crate::codes::{
    IC_GET_HOLDER_ROW, IC_GET_ROW, IC_KNOWN_GET_FLAT_ROW, IC_KNOWN_GET_ROW,
    IC_KNOWN_SET_ADMITTED_ROW, IC_KNOWN_SET_FLAT_ADMITTED_ROW, IC_KNOWN_SET_FLAT_ROW,
    IC_KNOWN_SET_INT_ADMITTED_ROW, IC_KNOWN_SET_INT_FLAT_ADMITTED_ROW, IC_KNOWN_SET_INT_FLAT_ROW,
    IC_KNOWN_SET_INT_ROW, IC_KNOWN_SET_ROW, IC_PROOF_ROW, IC_SET_INT_ROW, MEM,
};
use crate::heap_rows::{payload, word_at};
use crate::layout::JS_STEP_OBJECT_RECORD_BASE;
use crate::numeric::{HOLE_A, Out, S, deliver, is_int_bits, number_word};
use crate::places::deliver_number;
use crate::places::{DEST, LEFT, Places, finish_chained, operand_object, site_object};
use crate::places_property::{Callout, planned_frame};
use crate::stage::StencilStage;
use crate::staged::ic::{self, IcOp};
use crate::staged::ic_flat::own_field_flat;
use crate::staged::object::{Form, direct_object_record, object_record_at};
use crate::staged::stencil_rows::{
    step_field_read_of, step_field_set_of, step_known_get_flat_of, step_known_get_of,
    step_known_store_of, step_receiver_proof_of,
};

use crate::staged::slot_store::{proved_flat_store, proved_known_store, store_admitted};
use crate::staged::value::direct_object_id;
use crate::staged::{Stage, Step, op_kind};
use crate::typed_ir::Representation;
use crate::words::{hole, hole64};

/// The first hole of an entry's own operands: the two before it are the row's frame operands.
const ENTRY_HOLES: u8 = 2;

/// The holder's read of the receiver's prototype slot, as the planned frame's ops name it (`IC_GET_HOLDER_ROW`).
#[inline(always)]
fn holder_read(stage: &mut StencilStage, places: Places, receiver: u64) -> (Step<u64, ()>, S) {
    let ops = [
        IcOp::GuardShape(0),
        IcOp::Prototype,
        IcOp::GuardShape(0),
        IcOp::LoadPrototypeSlot(0),
    ];
    let mut frame = planned_frame(places, ops, Callout::Plan);
    frame.view.receiver = Some(receiver);
    let step = step_field_read_of::<{ op_kind::GET_FIELD }, _, _>(
        stage,
        &mut frame,
        FieldBase::register(LEFT),
        DEST,
    );
    (step, frame.s)
}

/// The own slot's read of the receiver, as the planned frame's ops name it (`IC_GET_ROW`).
#[inline(always)]
fn own_read(stage: &mut StencilStage, places: Places, receiver: u64) -> (Step<u64, ()>, S) {
    let ops = [
        IcOp::GuardShape(0),
        IcOp::LoadSlot {
            slot: 0,
            form: Form::Either,
            storage_len: 1,
            rep: Representation::Tagged,
        },
    ];
    let mut frame = planned_frame(places, ops, Callout::Plan);
    frame.view.receiver = Some(receiver);
    let step = step_field_read_of::<{ op_kind::GET_FIELD }, _, _>(
        stage,
        &mut frame,
        FieldBase::register(LEFT),
        DEST,
    );
    (step, frame.s)
}

/// A get: `GetField` of the receiver (above the destination in hole 0) through the entry's ops, the own slot (`GuardShape`,
/// `LoadSlot`) or the prototype's (`Prototype`, then the holder's shape and its arena slot); the
/// word goes to the destination `D`.
#[inline(always)]
fn get_row<const HOLDER: bool, const CHAINED: bool, const D: u8>(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    // The receiver is the word above the destination's offset in hole 0 (`site_object`), not hole 1's.
    let receiver = site_object(&s);
    let places = Places::new::<D, MEM, MEM>(s);
    let (step, s) = if HOLDER {
        holder_read(&mut stage, places, receiver)
    } else {
        own_read(&mut stage, places, receiver)
    };
    finish_chained::<CHAINED>(s, step, |s, word| deliver::<D>(s, word))
}

/// A set: `SetField` of the value (`A`, hole 1) into the receiver (hole 0), through the entry's
/// flat own slot (`FlatStore`); an int32 row takes int32 values only, so no compiled read of the
/// slot's type is widened.
#[inline(always)]
fn set_row<const INT: bool, const CHAINED: bool, const A: u8>(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    let mut frame = planned_frame(Places::new::<MEM, A, MEM>(s), [], Callout::FlatStore { int: INT });
    let step = step_field_set_of::<{ op_kind::SET_FIELD }, _, _>(
        &mut stage,
        &mut frame,
        LEFT,
        Some(DEST),
    );
    finish_chained::<CHAINED>(frame.s, step, |s, _| Out::Next(s))
}

/// The own slot of the receiver known to be a direct object (`ic::own_field`: hole 2 the shape, hole 3 the
/// slot's flat byte offset), with no family test. Where `NUMBER`, the slot's type is proved a Number by the
/// fact store: the code holds the slot's observed type as a dependency (`SlotDependency`, which a widening
/// retires it over), and the shape compare proves the slot is that one, so every word the read meets is a
/// Number (an int word or a double; a narrow form holds int words only) and the destination takes it with
/// no tag test and no exit (`deliver_number`).
#[inline(always)]
fn known_get<const D: u8, const NUMBER: bool>(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    let records = word_at(payload, JS_STEP_OBJECT_RECORD_BASE);
    let word = step_known_get_of(&mut stage, (site_object(&s), records), ());
    finish_chained::<true>(s, word.map_or(Step::Unresolved, Step::Value), |s, word| {
        if NUMBER {
            deliver_number::<D>(s, word)
        } else {
            deliver::<D>(s, word)
        }
    })
}

/// The own slot of the receiver known to be a direct object of the exact shape in flat form (`SHAPE_FLAT_ROW`,
/// `base_region::proofs`): the arena run's slot at hole 3, its byte offset, with no compare; hole 2 is not read.
#[inline(always)]
fn known_get_flat<const D: u8>(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES + 1, payload as u64);
    let records = word_at(payload, JS_STEP_OBJECT_RECORD_BASE);
    let word = step_known_get_flat_of(&mut stage, (site_object(&s), records));
    finish_chained::<true>(s, Step::Value(word), |s, word| deliver::<D>(s, word))
}

/// The Number in the value place stored to the flat slot (its byte offset is the last hole the row reads) of the receiver
/// known to be a direct object where the atom (hole 2) is admitted (`store_admitted`) and the receiver is of the exact
/// shape at hole 3; an int32 slot (`INT`) takes int32 words only. `FLAT`: the entry proved the shape and flat form
/// (`SHAPE_FLAT_ROW`), so no shape is compared and the offset follows the atom (hole 3), or is hole 2 where `ADMITTED`.
#[inline(always)]
fn known_set<const INT: bool, const A: u8, const ADMITTED: bool, const FLAT: bool>(
    s: S,
    payload: usize,
) -> Out {
    let stored = known_store::<INT, A, ADMITTED, FLAT>(&s, payload);
    finish_chained::<true>(s, stored.map_or(Step::Unresolved, Step::Value), |s, _| {
        Out::Next(s)
    })
}

/// The store `known_set` makes: the Number of its value place into the flat slot the receiver proves. The word it stored,
/// or `None` where the row leaves with nothing written.
#[inline(always)]
fn known_store<const INT: bool, const A: u8, const ADMITTED: bool, const FLAT: bool>(
    s: &S,
    payload: usize,
) -> Option<u64> {
    let word = number_word::<A, HOLE_A>(s).filter(|word| !INT || is_int_bits(*word))?;
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    // An admitted store's run-level test is the region's entry row (`STORES_ROW`), which held with no call since.
    let specialized = (!ADMITTED).then(|| stage.stores_specialized(payload as u64));
    let records = word_at(payload, JS_STEP_OBJECT_RECORD_BASE);
    let receiver = (operand_object(s), records);
    step_known_store_of::<INT, FLAT, _>(&mut stage, receiver, specialized, word, ())?;
    Some(word)
}

/// Continues where the object register at hole 0 is a direct object and the VM has an object table
/// (`receiver`), else leaves through exit 0.
#[inline(always)]
fn proof(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    let records = word_at(payload, JS_STEP_OBJECT_RECORD_BASE);
    match step_receiver_proof_of(&mut stage, (operand_object(&s), records), ()) {
        Some(()) => Out::Next(s),
        None => Out::Exit(s),
    }
}

/// The cache row `KIND` (a code of `codes.rs`); `CHAINED` as above; `D` is a get's destination
/// place and `A` a store's value place.
#[inline(always)]
pub(crate) fn run<const KIND: u8, const CHAINED: bool, const D: u8, const A: u8>(s: S) -> Out {
    let payload = payload(&s);
    match KIND {
        IC_GET_ROW => get_row::<false, CHAINED, D>(s, payload),
        IC_GET_HOLDER_ROW => get_row::<true, CHAINED, D>(s, payload),
        IC_PROOF_ROW => proof(s, payload),
        // A known get is always followed by its site row, so its entry flag says instead whether the
        // fact store proved the slot a Number (`false`: proved; `base_region::plan::ic_plan`).
        IC_KNOWN_GET_ROW if CHAINED => known_get::<D, false>(s, payload),
        IC_KNOWN_GET_ROW => known_get::<D, true>(s, payload),
        IC_KNOWN_GET_FLAT_ROW => known_get_flat::<D>(s, payload),
        _ => store_run::<KIND, CHAINED, A>(s, payload),
    }
}

/// The cache rows that write: the known stores (int32, admitted and flat variants) and the set rows, the generic
/// set row taking every kind no other arm names.
#[inline(always)]
fn store_run<const KIND: u8, const CHAINED: bool, const A: u8>(s: S, payload: usize) -> Out {
    match KIND {
        IC_SET_INT_ROW => set_row::<true, CHAINED, A>(s, payload),
        IC_KNOWN_SET_ROW => known_set::<false, A, false, false>(s, payload),
        IC_KNOWN_SET_INT_ROW => known_set::<true, A, false, false>(s, payload),
        IC_KNOWN_SET_ADMITTED_ROW => known_set::<false, A, true, false>(s, payload),
        IC_KNOWN_SET_INT_ADMITTED_ROW => known_set::<true, A, true, false>(s, payload),
        IC_KNOWN_SET_FLAT_ROW => known_set::<false, A, false, true>(s, payload),
        IC_KNOWN_SET_INT_FLAT_ROW => known_set::<true, A, false, true>(s, payload),
        IC_KNOWN_SET_FLAT_ADMITTED_ROW => known_set::<false, A, true, true>(s, payload),
        IC_KNOWN_SET_INT_FLAT_ADMITTED_ROW => known_set::<true, A, true, true>(s, payload),
        _ => set_row::<false, CHAINED, A>(s, payload),
    }
}
