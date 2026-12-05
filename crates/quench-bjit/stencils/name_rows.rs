//! The add and naming rows: a property added along a shape edge to a record, and a function
// HAND-WRITTEN [Operation AddSite; Operation NamingSite]
// Why: builds the AddSite and NamingSite operations by hand, one row per shape, with the lane's own words and holes.
// Delete by: decode each row from the instruction through Operation decode, so the staged add and naming rows own the shapes.
//! named through its shape. Each row builds the staged `Operation::AddSite` or `Operation::NamingSite`
//! (`staged/heap.rs`, over `add::site_add` and `naming::site_name`) with the words its hole and payload
//! give, and runs it on `StencilStage` over the row's places. The payload reads of the records and the
//! empty string are `Places` methods (`places_names.rs`).

use crate::codes::{
    ADD_AFTER_AT, ADD_ARENA_ROW, ADD_EITHER_ROW, ADD_LINK_AT, ADD_LINK_BITS, ADD_OBJECT_AT,
    ADD_PACKED_ROW, ADD_SLOT_BITS, MEM, NAME_EITHER_ROW, NAME_FUNCTION_AT, THIS_ADD_ARENA_ROW,
    THIS_ADD_EITHER_ROW, THIS_ADD_PACKED_ROW,
};
use crate::heap_rows::{context_word, word_at};
use crate::layout::{CONTEXT_THIS, JS_STEP_PROPERTY_BUFFER, PROPERTY_BUFFER_BASE};
use crate::numeric::{HOLE_A, HOLE_B, Out, S};
use crate::places::{LEFT, Places, finish_fast};
use crate::stage::StencilStage;
use crate::staged::object::Form;
use crate::staged::{Frame, Operation, Step, add, op_kind, step_of};
use crate::words::hole64;

/// The shape edge a site names: the before-shape in the low half of `shapes`, the after-shape above `ADD_AFTER_AT`,
/// and the slot in the low `ADD_SLOT_BITS` of `site`.
#[inline(always)]
fn site_edge(shapes: u64, site: u64) -> add::Edge<u64> {
    add::Edge {
        before: shapes & u64::from(u32::MAX),
        after: shapes >> ADD_AFTER_AT,
        slot: site & ((1 << ADD_SLOT_BITS) - 1),
    }
}

// HAND-WRITTEN [Operation AddSite]
// Why: matches the add site by receiver prototype and name by hand to choose the hit continuation for the stencil.
// Delete by: a site query on the staged AddSite row (staged/add.rs) answers the prototype and name match, replacing this hand-built check.
/// The add row of `form`: the value operand (hole 1) is added to `object` by the transition hole 0
/// (before-shape below `ADD_AFTER_AT`, after-shape above) and hole 2 (slot, and with `CHAINED` the
/// prototype link the receiver must have) name (`Operation::AddSite`, `add::site_add`); a hit continues at TAKEN.
#[inline(always)]
// HAND-WRITTEN [Operation AddSite]
// Why: reads the property buffer word and builds the add row by hand with its chained and object parameters.
// Delete by: decode the AddSite row from the instruction and let staged/add.rs take the buffer word, leaving only the instantiation here.
fn add_row<const A: u8, const CHAINED: bool>(
    s: S,
    payload: usize,
    form: Form,
    object: impl FnOnce(u64) -> u64,
) -> Out {
    let header = word_at(payload, JS_STEP_PROPERTY_BUFFER) as usize;
    let mut stage = StencilStage::storing(HOLE_B, word_at(header, PROPERTY_BUFFER_BASE), payload);
    let mut frame = Places::new::<MEM, A, MEM>(s);
    let (shapes, site) = (hole64::<0>(), hole64::<HOLE_B>());
    let edge = site_edge(shapes, site);
    let link = CHAINED.then(|| (site >> ADD_LINK_AT) & ((1 << ADD_LINK_BITS) - 1));
    let records = frame.object_records();
    let object = object(site >> ADD_OBJECT_AT);
    let value = frame.tagged(&mut stage, LEFT);
    let done = matches!(
        step_of::<{ op_kind::ADD_SITE }, _, _>(
            &mut stage,
            &mut frame,
            Operation::AddSite {
                records,
                object,
                edge,
                link,
                form,
                value
            }
        ),
        Step::Value(_)
    );
    finish_fast(frame, done)
}

/// The add row of `form` to the object register whose frame offset hole 2 carries.
#[inline(always)]
fn register_add_row<const A: u8, const CHAINED: bool>(s: S, payload: usize, form: Form) -> Out {
    let frame = s.frame;
    add_row::<A, CHAINED>(s, payload, form, |offset| word_at(frame, offset as usize))
}

/// The add row of `form` to the activation's receiver, which its window's header holds.
#[inline(always)]
fn this_add_row<const A: u8, const CHAINED: bool>(s: S, payload: usize, form: Form) -> Out {
    let receiver = context_word(s.frame, CONTEXT_THIS);
    add_row::<A, CHAINED>(s, payload, form, |_| receiver)
}

/// The naming row of `form`: the function in the frame slot hole 2 names takes the name word hole 1 holds
// HAND-WRITTEN [Operation NamingSite]
// Why: matches the naming site by shape by hand, choosing the name hit continuation from the slot the hole carries.
// Delete by: a naming site query in staged/naming.rs should answer the shape match, so this stencil reads the row instead.
/// in the slot hole 2 carries, along the shapes hole 0 carries (`Operation::NamingSite`, `naming::site_name`);
/// a hit continues at TAKEN.
#[inline(always)]
// HAND-WRITTEN [Operation NamingSite]
// Why: reads the property buffer word and builds the naming row by hand for each receiver form.
// Delete by: decode the NamingSite row from the instruction and run its staged step, so this function only instantiates the row.
fn name_row(s: S, payload: usize, form: Form) -> Out {
    let header = word_at(payload, JS_STEP_PROPERTY_BUFFER) as usize;
    let mut stage = StencilStage::storing(HOLE_B, word_at(header, PROPERTY_BUFFER_BASE), payload);
    let mut frame = Places::new::<MEM, MEM, MEM>(s);
    let (shapes, site) = (hole64::<0>(), hole64::<HOLE_B>());
    let edge = site_edge(shapes, site);
    let function = word_at(frame.s.frame, (site >> NAME_FUNCTION_AT) as usize);
    let records = frame.function_records();
    let naming = (edge, frame.empty_string());
    let name = hole64::<HOLE_A>();
    let done = matches!(
        step_of::<{ op_kind::NAMING_SITE }, _, _>(
            &mut stage,
            &mut frame,
            Operation::NamingSite {
                records,
                function,
                naming,
                form,
                name
            }
        ),
        Step::Value(_)
    );
    finish_fast(frame, done)
}

/// The add or naming row of kind `KIND`: `ENTRY` is `CHAINED` for an add.
#[inline(always)]
pub(crate) fn run<const KIND: u8, const ENTRY: bool, const A: u8>(s: S, payload: usize) -> Out {
    match KIND {
        ADD_PACKED_ROW => register_add_row::<A, ENTRY>(s, payload, Form::Packed),
        ADD_ARENA_ROW => register_add_row::<A, ENTRY>(s, payload, Form::Arena),
        ADD_EITHER_ROW => register_add_row::<A, ENTRY>(s, payload, Form::Either),
        THIS_ADD_PACKED_ROW => this_add_row::<A, ENTRY>(s, payload, Form::Packed),
        THIS_ADD_ARENA_ROW => this_add_row::<A, ENTRY>(s, payload, Form::Arena),
        THIS_ADD_EITHER_ROW => this_add_row::<A, ENTRY>(s, payload, Form::Either),
        NAME_EITHER_ROW => name_row(s, payload, Form::Either),
        _ => name_row(s, payload, Form::Arena),
    }
}
