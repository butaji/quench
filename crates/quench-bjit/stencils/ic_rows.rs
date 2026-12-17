//! The inline-cache rows: a property read or store whose site observed the receiver's shape,
//! as the shared staged IC (`staged/ic.rs`, `staged/slot_store.rs`) run on `StencilStage`. One
//! row is one cache entry; a site of several entries is a chain of rows (`CHAINED`).
//!
//! A get takes its destination in hole 0 and its receiver in hole 4. A fourth fact
//! moves the receiver into the upper half of hole 0. Hole 1 holds the
//! upper-word table for decoding packed references. The receiver shape is hole 2.
//! A layout-guarded read takes the id in hole 2 and its displacement in hole 3.
//! A shape-guarded own read takes the wide and packed byte offsets in holes 3 and 4. A prototype
//! read takes the holder shape and its wide offset there instead. A store takes
//! the receiver offset, value, atom, shape and wide offset in that order.
//! The stitcher supplies these operands from the site's cache record.
//!
//! Outcomes. A hit continues at `HOLE_NEXT`, or at `HOLE_TAKEN` where the row is `CHAINED`: the
//! stitcher points it past the rest of the site's chain. A miss of a `CHAINED` row falls to
//! `HOLE_NEXT`, the site's next entry; the last entry's miss, and a destination that cannot hold
//! the value, leave through exit 0 with nothing written, so the interpreter runs the
//! instruction. Receiver proofs (a direct object, the record table present) are per-execution
//! facts, proved once per row.
//!
//! A dynamic own read checks the shape and supported forms together. The inline
//! bit selects the load. Each load uses the displacement derived from the same slot
//! by `SlotOffsets::of`. Any future re-patching must update the shape and both
//! displacements together under the corresponding shape dependencies.

use quench_edge::ShapeId;
use crate::codes::{
    IC_GET_ARENA_ROW, IC_GET_HOLDER_ROW, IC_GET_PACKED_ROW, IC_GET_ROW, IC_KNOWN_GET_FLAT_ROW, IC_KNOWN_GET_ROW,
    IC_KNOWN_SET_ADMITTED_ROW, IC_KNOWN_SET_FLAT_ADMITTED_ROW, IC_KNOWN_SET_FLAT_ROW,
    IC_KNOWN_SET_INT_ADMITTED_ROW, IC_KNOWN_SET_INT_FLAT_ADMITTED_ROW, IC_KNOWN_SET_INT_FLAT_ROW,
    IC_KNOWN_SET_INT_ROW, IC_KNOWN_SET_ROW, IC_PROOF_ROW, IC_SET_INT_ROW, MEM, PINF, SITE_OBJECT_AT,
};
use crate::places::{DEST, LEFT, Places, deliver, read_place, stage, tagged_place, widen};
use crate::places_property::{Callout, planned_frame, planned_read, site_object};
use crate::stage::StencilStage;
use crate::staged::ic::{IcOp};
use crate::staged::object::{Form};
use crate::staged::stencil_rows::{
    step_field_set_of, step_known_get_flat_of, step_known_get_of,
    step_known_store_of, step_receiver_proof_of,
};

use crate::staged::{Stage, Step, value};
use crate::typed_ir::{Rep, Type};
use crate::words::{HOLE_A, Out, S, hole64, hop, is_double_bits, is_int_bits, payload, word_at};

/// The first hole of an entry's own operands: the two before it are the row's frame operands.
const ENTRY_HOLES: u8 = 2;

/// Four site facts occupy every hole after the destination (`ReadFrame::bind`).
#[inline(always)]
fn packed_site_object(s: &S) -> u64 {
    word_at(s.frame, (hole64::<0>() >> SITE_OBJECT_AT) as usize)
}

/// `deliver` of a `word` the fact store proved a Number (an int word or a double, `ic_rows::known_get`): a
/// pinned double takes it with no tag test and no exit, an int word converted; any other place as `deliver`.
#[inline(always)]
fn deliver_number<const D: u8>(mut s: S, word: u64) -> Out {
    match D {
        PINF.. => {
            let bits = if is_double_bits(word) { word } else { widen(word) };
            s.f[(D - PINF) as usize] = f64::from_bits(bits);
            Out::Next(s)
        }
        _ => deliver::<D>(s, word),
    }
}

/// The outcome of a chained row's staged step over its frame `s`: a value continues through `hit` (the row's delivery),
/// and a chained row's hit skips the site's other entries (TAKEN); a leave continues at the site's next entry where the
/// row is chained (NEXT), else leaves through EXIT0 with nothing written.
#[inline(always)]
fn finish_chained<const CHAINED: bool>(
    s: S,
    step: Step<u64, ()>,
    hit: impl FnOnce(S, u64) -> Out,
) -> Out {
    match step {
        Step::Value(word) => {
            let out = hit(s, word);
            if CHAINED { hop(out) } else { out }
        }
        _ if CHAINED => Out::Next(s),
        _ => Out::Exit(s),
    }
}

/// The holder's read of the receiver's prototype slot, as the planned frame's ops name it (`IC_GET_HOLDER_ROW`).
#[inline(always)]
fn holder_read(stage: &mut StencilStage, places: Places, receiver: u64) -> (Step<u64, ()>, S) {
    let ops = [
        IcOp::GuardShape(ShapeId::from_raw(0)),
        IcOp::Prototype,
        IcOp::GuardShape(ShapeId::from_raw(0)),
        IcOp::LoadPrototypeSlot(0),
    ];
    planned_read(stage, places, receiver, ops)
}

/// The own slot's read of the receiver, as the planned frame's ops name it (`IC_GET_ROW`).
#[inline(always)]
fn own_read(stage: &mut StencilStage, places: Places, receiver: u64) -> (Step<u64, ()>, S) {
    let ops = [
        IcOp::GuardShape(ShapeId::from_raw(0)),
        IcOp::LoadSlot {
            slot: 0,
            form: Form::Either,
            storage_len: 1,
            rep: Rep::Tagged,
        },
    ];
    planned_read(stage, places, receiver, ops)
}

/// Project the receiver's own or prototype read into destination `D`.
#[inline(always)]
fn get_row<const KIND: u8, const CHAINED: bool, const D: u8>(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    let places = Places::new::<D, MEM, MEM>(s);
    let (step, s) = match KIND {
        IC_GET_HOLDER_ROW => holder_read(&mut stage, places, packed_site_object(&s)),
        IC_GET_ROW => own_read(&mut stage, places, packed_site_object(&s)),
        _ => {
            let form = if KIND == IC_GET_PACKED_ROW { Form::Packed } else { Form::Arena };
            let plan = crate::staged::property::OwnRead::for_form(
                quench_edge::LayoutId::from_raw(0), 0, form,
            );
            planned_read(&mut stage, places, site_object(&s), plan)
        }
    };
    finish_chained::<CHAINED>(s, step, |s, word| deliver::<D>(s, word))
}

/// A set: `SetField` of the value (`A`, hole 1) into the receiver (hole 0), through the entry's
/// flat own slot past the store gate (`FlatStore`); an int32 row takes int32 values only, so no
/// compiled read of the slot's type is widened.
#[inline(always)]
fn set_row<const INT: bool, const CHAINED: bool, const A: u8>(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    let mut frame = planned_frame(Places::new::<MEM, A, MEM>(s), [], Callout::FlatStore { int: INT });
    let step = step_field_set_of(
        &mut stage,
        &mut frame,
        LEFT,
        Some(DEST),
    );
    finish_chained::<CHAINED>(frame.s, step, |s, _| Out::Next(s))
}

/// The own slot of the receiver known to be a direct object (`ic::own_field`: hole 2 the shape, holes 3 and 4
/// the wide and packed byte offsets), with no family test. Where `NUMBER`, the slot's type is proved a Number by the
/// fact store: the code holds the slot's observed type as a dependency (`SlotDependency`, which a widening
/// retires it over), and the shape compare proves the slot is that one, so every word the read meets is a
/// Number (an int word or a double; a narrow form holds int words only) and the destination takes it with
/// no tag test and no exit (`deliver_number`).
#[inline(always)]
fn known_get<const D: u8, const NUMBER: bool>(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    let word = step_known_get_of(&mut stage, packed_site_object(&s), ());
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
    let word = step_known_get_flat_of(&mut stage, site_object(&s));
    hop(deliver::<D>(s, word))
}

/// The tagged word of a Number operand a store writes.
#[inline]
fn number_word<const P: u8, const H: u8>(s: &S) -> Option<u64> {
    let word = tagged_place::<P, H>(s);
    if P == MEM && !(value::is_kind(&mut stage(), word, value::Kind::Int32) || value::is_kind(&mut stage(), word, value::Kind::Double)) {
        return None;
    }
    Some(word)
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

/// The store `known_set` makes: the word of its value place into the flat slot the receiver proves, a Number past the
/// immediate gate, any other word past the barrier's. The word it stored, or `None` where the row leaves with nothing
/// written.
#[inline(always)]
fn known_store<const INT: bool, const A: u8, const ADMITTED: bool, const FLAT: bool>(
    s: &S,
    payload: usize,
) -> Option<u64> {
    let (word, fact) = match number_word::<A, HOLE_A>(s) {
        Some(word) => (word, Type::NUMBER),
        None => (tagged_place::<A, HOLE_A>(s), Type::ANY),
    };
    if INT && !is_int_bits(word) {
        return None;
    }
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    // An admitted store's run-level test is the region's entry row (`STORES_ROW`), which held with no call since.
    let specialized = (!ADMITTED).then(|| stage.stores_specialized(payload as u64));
    step_known_store_of::<INT, FLAT, _>(&mut stage, read_place::<MEM, 0>(s), specialized, (word, fact), ())?;
    Some(word)
}

/// Continues where the object register at hole 0 is a direct object and the VM has an object table
/// (`receiver`), else leaves through exit 0.
#[inline(always)]
fn proof(s: S, payload: usize) -> Out {
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    match step_receiver_proof_of(&mut stage, read_place::<MEM, 0>(&s), ()) {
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
        IC_GET_ROW | IC_GET_HOLDER_ROW | IC_GET_PACKED_ROW | IC_GET_ARENA_ROW => {
            get_row::<KIND, CHAINED, D>(s, payload)
        }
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
