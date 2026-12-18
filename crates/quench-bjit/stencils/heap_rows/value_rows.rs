//! The value rows of the heap rows: a string's code unit and integer parse, and an empty object or array taken from
//! its cursor's run (`heap_rows.rs`).

use crate::stage::{StencilStage, bound_stage};
use crate::staged::Family;
use crate::staged::elements::ArrayRecords;
use crate::staged::object::ObjectRecords;
use super::*;


/// `charCodeAt` of the flat string in the frame slot at hole 1, at the int32 index at hole 2 where it is in range: the code unit
/// (`code_units::code_unit`), an int32. Any other receiver, form, index or unit leaves with nothing written.
#[inline(always)]
fn char_code_at_row<const D: u8, const B: u8>(s: S) -> Out {
    let index = need!(s, index_of::<B, HOLE_B>(&s));
    let mut frame = Places::new::<D, MEM, B>(s);
    let mut stage = bound_stage(&s, 0);
    let base = frame.read(&mut stage, LEFT);
    let index = index as i64 as u64;
    let unit = need!(
        frame.s,
        step_char_code_at_of(&mut stage, base, index, ())
    );
    deliver::<D>(frame.s, int_bits(unit as u32 as i32))
}

/// `parseInt` of the flat string in the frame slot at hole 1, in radix 10: the int32 `parse_int::decimal_int32_row` answers over its
/// code units. Any other text leaves with nothing written.
#[inline(always)]
fn parse_int_row<const D: u8>(s: S) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let mut stage = bound_stage(&s, 0);
    let base = frame.read(&mut stage, LEFT);
    let value = need!(frame.s, step_parse_int_of(&mut stage, base, ()));
    deliver::<D>(frame.s, int_bits(value))
}


/// The staged empty allocation of kind `KIND` (`step_empty_allocation_of`) over the cursor and the template the payload's
/// words name for the kind (the record table, layout and words): the direct reference it makes, if its run holds.
#[inline(always)]
fn empty_allocation<const KIND: u8>(payload: usize) -> Option<u64> {
    match KIND {
        EMPTY_OBJECT_ROW => empty_allocation_of::<ObjectRecords>(
            payload,
            (
                JS_STEP_OBJECT_CURSOR,
                DIRECT_OBJECT_TAG,
                JS_STEP_EMPTY_OBJECT_LAYOUT,
                JS_STEP_EMPTY_OBJECT_PAYLOAD,
            ),
        ),
        EMPTY_ONE_BASED_ARRAY_ROW => empty_allocation_of::<ArrayRecords>(
            payload,
            (
                JS_STEP_ARRAY_CURSOR,
                DIRECT_ARRAY_TAG,
                JS_STEP_EMPTY_ONE_BASED_ARRAY_LAYOUT,
                JS_STEP_EMPTY_ONE_BASED_ARRAY_PAYLOAD,
            ),
        ),
        _ => empty_allocation_of::<ArrayRecords>(
            payload,
            (
                JS_STEP_ARRAY_CURSOR,
                DIRECT_ARRAY_TAG,
                JS_STEP_EMPTY_ARRAY_LAYOUT,
                JS_STEP_EMPTY_ARRAY_PAYLOAD,
            ),
        ),
    }
}

/// The empty allocation of family `F` over the cursor and template words at `(cursor, tag, layout, words)`
/// (dispatch-head offsets), the records being `F`'s.
#[inline(always)]
fn empty_allocation_of<F: Family>(payload: usize, (cursor_at, tag, layout_at, words_at): (usize, u64, usize, usize)) -> Option<u64> {
    let template = Template {
        layout: word_at(payload, layout_at),
        words: word_at(payload, words_at),
        tag,
    };
    let cursor = word_at(payload, cursor_at);
    let mut stage = StencilStage::from_hole(0);
    stage.bind_dispatch(payload);
    step_empty_allocation_of::<_, F>(&mut stage, cursor, template, ())
}

/// An empty allocation of kind `KIND` (`EMPTY_OBJECT_ROW`, `EMPTY_ARRAY_ROW`, or `EMPTY_ONE_BASED_ARRAY_ROW`):
/// while the kind's cursor has a run left (`next < limit`) and its template is captured, the cursor's `next` is
/// bumped, the record of the bumped id gets the template's two words, and the destination (hole 0) takes the direct
/// reference of that id, hopping past the slow helper to TAKEN. No occupancy is written: the run was occupied when
/// it was claimed. Every other case exits 0 with nothing written, so the lane's helper or the interpreter makes the
/// object. Nothing here can panic.
#[inline(always)]
fn empty_row<const KIND: u8, const D: u8>(s: S, payload: usize) -> Out {
    // A tagged reference cannot land in an int or double place: such a destination leaves before anything is written.
    if D == MEMINT || (PIN..=LAST_INT_PIN).contains(&D) || D >= PINF {
        return Out::Exit(s);
    }
    let value = need!(s, empty_allocation::<KIND>(payload));
    crate::words::hop(deliver::<D>(s, value))
}

/// The value row of `KIND` (`heap_rows::families`' `Heap`): a string step, else an empty allocation.
#[inline(always)]
pub(super) fn run<const KIND: u8, const D: u8, const B: u8>(s: S, payload: usize) -> Out {
    match KIND {
        CHAR_CODE_AT_ROW => char_code_at_row::<D, B>(s),
        PARSE_INT_ROW => parse_int_row::<D>(s),
        _ => empty_row::<KIND, D>(s, payload),
    }
}
