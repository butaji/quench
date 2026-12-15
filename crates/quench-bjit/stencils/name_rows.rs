//! The add rows: a property added along a shape edge to a record. Each row's operation is built by the family
//! `stencil_rows/environment.rs` (`step_add_site_of`) from the words its hole and payload give, and runs on
//! `StencilStage` over the row's places. The payload reads of the records are `Places` methods (`places_names.rs`).

use crate::codes::{
    ADD_ARENA_ROW, ADD_EITHER_ROW, ADD_LINK_AT, ADD_LINK_BITS, ADD_OBJECT_AT, ADD_PACKED_ROW, MEM,
    THIS_ADD_ARENA_ROW, THIS_ADD_PACKED_ROW, site_edge,
};
use crate::layout::CONTEXT_THIS;
use crate::places::{LEFT, Places, finish_fast};
use crate::stage::StencilStage;
use crate::staged::object::Form;
use crate::staged::stencil_rows::step_add_site_of;
use crate::staged::{Frame, add, op_kind};
use crate::words::{HOLE_B, Out, S, context_word, hole64, word_at};

/// The add row of `form` to `object`: the value operand (hole 1) is added to `object` by the transition hole 0
/// (before-shape below `ADD_AFTER_AT`, after-shape above) and hole 2 (slot, and with `CHAINED` the
/// prototype link the receiver must have) name (`AddSite`, `add::site_add`); a hit continues at TAKEN.
#[inline(always)]
fn add_row<const A: u8, const CHAINED: bool>(
    s: S,
    payload: usize,
    form: Form,
    object: impl FnOnce(u64) -> u64,
) -> Out {
    let mut stage = StencilStage::with_payload(HOLE_B, payload as u64);
    let mut frame = Places::new::<MEM, A, MEM>(s);
    let (shapes, site) = (hole64::<0>(), hole64::<HOLE_B>());
    let [before, after, slot] = site_edge(shapes, site);
    let edge = add::Edge {
        before,
        after,
        slot,
    };
    let link = CHAINED.then(|| (site >> ADD_LINK_AT) & ((1 << ADD_LINK_BITS) - 1));
    let object = object(site >> ADD_OBJECT_AT);
    let value = frame.tagged(&mut stage, LEFT);
    let done = step_add_site_of::<op_kind::kind_types::AddSite_, _, _>(
        &mut stage, &mut frame, object, edge, link, form, value,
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

/// The add row of kind `KIND`: `ENTRY` is `CHAINED` for an add. The family (`heap_rows::family`) admits only add kinds
/// here, so the last arm is the receiver's either-form row.
#[inline(always)]
pub(crate) fn run<const KIND: u8, const ENTRY: bool, const A: u8>(s: S, payload: usize) -> Out {
    match KIND {
        ADD_PACKED_ROW => register_add_row::<A, ENTRY>(s, payload, Form::Packed),
        ADD_ARENA_ROW => register_add_row::<A, ENTRY>(s, payload, Form::Arena),
        ADD_EITHER_ROW => register_add_row::<A, ENTRY>(s, payload, Form::Either),
        THIS_ADD_PACKED_ROW => this_add_row::<A, ENTRY>(s, payload, Form::Packed),
        THIS_ADD_ARENA_ROW => this_add_row::<A, ENTRY>(s, payload, Form::Arena),
        _ => this_add_row::<A, ENTRY>(s, payload, Form::Either),
    }
}
