//! Cache rows that prove the receiver or consume that proof.

use crate::codes::{
    IC_KNOWN_GET_FLAT_ROW, IC_KNOWN_GET_ROW,
    IC_KNOWN_SET_ADMITTED_ROW, IC_KNOWN_SET_FLAT_ADMITTED_ROW, IC_KNOWN_SET_FLAT_ROW,
    IC_KNOWN_SET_INT_ADMITTED_ROW, IC_KNOWN_SET_INT_FLAT_ADMITTED_ROW, IC_KNOWN_SET_INT_FLAT_ROW,
    IC_KNOWN_SET_INT_ROW, IC_KNOWN_SET_ROW, IC_PROOF_ROW, MEM, PINF,
};
use crate::ic_chain::{ENTRY_HOLES, finish_chained, packed_site_object};
use crate::stage::StencilStage;
use crate::places::{deliver, read_place, tagged_place, widen};
use crate::places_property::site_object;
use crate::staged::stencil_rows::{
    step_known_get_flat_of, step_known_get_of, step_known_store_of, step_receiver_proof_of,
};
use crate::staged::{Stage, Step};
use crate::typed_ir::Type;
use crate::words::{HOLE_A, Out, S, hop, is_double_bits, is_int_bits, payload};

/// `deliver` of a `word` the fact store proved a Number (an int word or a double, `known_get`): a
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
    finish_chained::<true, _>(s, word.map_or(Step::Unresolved, Step::Value), |s, word| {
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
    finish_chained::<true, _>(s, stored.map_or(Step::Unresolved, Step::Value), |s, ()| Out::Next(s))
}

/// The store `known_set` makes: the word of its value place into the flat slot the receiver proves, a Number past the
/// immediate gate, any other word past the barrier's. A miss leaves the slot untouched.
#[inline(always)]
fn known_store<const INT: bool, const A: u8, const ADMITTED: bool, const FLAT: bool>(
    s: &S,
    payload: usize,
) -> Option<()> {
    let word = tagged_place::<A, HOLE_A>(s);
    let int = is_int_bits(word);
    if INT && !int {
        return None;
    }
    // Only an unproved tagged slot needs a Number test for the store barrier.
    let fact = if A != MEM || int || is_double_bits(word) {
        Type::NUMBER
    } else {
        Type::ANY
    };
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    // An admitted store's run-level test is the region's entry row (`STORES_ROW`), which held with no call since.
    let specialized = (!ADMITTED).then(|| stage.stores_specialized(payload as u64));
    let receiver = read_place::<MEM, 0>(s);
    step_known_store_of::<INT, FLAT, _>(&mut stage, receiver, specialized, (word, fact), ())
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

/// An entry with a known receiver uses its entry flag for the slot proof.
#[inline(always)]
pub(crate) fn run<const KIND: u8, const ENTRY: bool, const D: u8, const A: u8>(s: S) -> Out {
    let payload = payload(&s);
    match KIND {
        IC_PROOF_ROW => proof(s, payload),
        // A known get is always followed by its site row, so its entry flag says instead whether the
        // fact store proved the slot a Number (`false`: proved; `base_region::plan::ic_plan`).
        IC_KNOWN_GET_ROW if ENTRY => known_get::<D, false>(s, payload),
        IC_KNOWN_GET_ROW => known_get::<D, true>(s, payload),
        IC_KNOWN_GET_FLAT_ROW => known_get_flat::<D>(s, payload),
        _ => store_run::<KIND, A>(s, payload),
    }
}

#[inline(always)]
fn store_run<const KIND: u8, const A: u8>(s: S, payload: usize) -> Out {
    match KIND {
        IC_KNOWN_SET_ROW => known_set::<false, A, false, false>(s, payload),
        IC_KNOWN_SET_INT_ROW => known_set::<true, A, false, false>(s, payload),
        IC_KNOWN_SET_ADMITTED_ROW => known_set::<false, A, true, false>(s, payload),
        IC_KNOWN_SET_INT_ADMITTED_ROW => known_set::<true, A, true, false>(s, payload),
        IC_KNOWN_SET_FLAT_ROW => known_set::<false, A, false, true>(s, payload),
        IC_KNOWN_SET_INT_FLAT_ROW => known_set::<true, A, false, true>(s, payload),
        IC_KNOWN_SET_FLAT_ADMITTED_ROW => known_set::<false, A, true, true>(s, payload),
        IC_KNOWN_SET_INT_FLAT_ADMITTED_ROW => known_set::<true, A, true, true>(s, payload),
        _ => unreachable!(),
    }
}
