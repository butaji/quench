//! The value rows of the heap rows: a string's code unit and integer parse, and an empty object or array taken from
//! its cursor's run (`heap_rows.rs`).

use super::*;


/// `charCodeAt` of the flat string in the frame slot at hole 1, at the int32 index at hole 2 where it is in range: the code unit
/// (`code_units::code_unit`), an int32. Any other receiver, form, index or unit leaves with nothing written.
#[inline(always)]
fn char_code_at_row<const D: u8, const B: u8>(s: S, payload: usize) -> Out {
    let index = need!(s, index_of::<B, HOLE_B>(&s));
    let mut frame = Places::new::<D, MEM, B>(s);
    let mut stage = StencilStage::from_hole(0);
    let base = frame.read(&mut stage, LEFT);
    let strings = word_at(payload, JS_STEP_STRING_RECORD_BASE);
    let index = index as i64 as u64;
    let unit = need!(
        frame.s,
        step_char_code_at_of(&mut stage, (strings, base), index, ())
    );
    deliver::<D>(frame.s, int_word(unit as u32 as i32))
}

/// `parseInt` of the flat string in the frame slot at hole 1, in radix 10: the int32 `parse_int::decimal_int32_row` answers over its
/// code units. Any other text leaves with nothing written.
#[inline(always)]
fn parse_int_row<const D: u8>(s: S, payload: usize) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let mut stage = StencilStage::from_hole(0);
    let base = frame.read(&mut stage, LEFT);
    let strings = word_at(payload, JS_STEP_STRING_RECORD_BASE);
    let value = need!(frame.s, step_parse_int_of(&mut stage, (strings, base), ()));
    deliver::<D>(frame.s, int_word(value))
}


/// The staged empty allocation of kind `KIND` (`step_empty_allocation_of`) over the cursor and the template the payload's
/// words name for the kind (the record table, layout and words): the direct reference it makes, if its run holds.
#[inline(always)]
fn empty_allocation<const KIND: u8>(payload: usize) -> Option<u64> {
    let (cursor_at, records_at, record_size, tag, layout_at, words_at) = if KIND == EMPTY_OBJECT_ROW
    {
        (
            JS_STEP_OBJECT_CURSOR,
            JS_STEP_OBJECT_RECORD_BASE,
            NATIVE_OBJECT_LAYOUT.record_size,
            DIRECT_OBJECT_TAG,
            JS_STEP_EMPTY_OBJECT_LAYOUT,
            JS_STEP_EMPTY_OBJECT_PAYLOAD,
        )
    } else {
        (
            JS_STEP_ARRAY_CURSOR,
            JS_STEP_ARRAY_RECORD_BASE,
            NATIVE_ARRAY_LAYOUT.record_size,
            DIRECT_ARRAY_TAG,
            JS_STEP_EMPTY_ARRAY_LAYOUT,
            JS_STEP_EMPTY_ARRAY_PAYLOAD,
        )
    };
    let template = Template {
        records: word_at(payload, records_at),
        record_size: record_size as u64,
        layout: word_at(payload, layout_at),
        words: word_at(payload, words_at),
        tag,
    };
    let cursor = word_at(payload, cursor_at);
    step_empty_allocation_of(&mut StencilStage::from_hole(0), cursor, template, ())
}

/// An empty allocation of kind `KIND` (`EMPTY_OBJECT_ROW` or `EMPTY_ARRAY_ROW`): while the kind's cursor has a
/// run left (`next < limit`) and its template is captured, the cursor's `next` is bumped, the record of the
/// bumped id gets the template's two words, and the destination (hole 0) takes the direct reference of that id.
/// No occupancy is written: the run was occupied when it was claimed. Every other case exits 0 with nothing
/// written, so the lane's helper or the interpreter makes the object. Nothing here can panic.
#[inline(always)]
fn empty_row<const KIND: u8, const D: u8>(s: S, payload: usize) -> Out {
    // A tagged reference cannot land in an int or double place: such a destination leaves before anything is written.
    if D == MEMINT || (PIN..=LAST_INT_PIN).contains(&D) || D >= PINF {
        return Out::Exit(s);
    }
    let value = need!(s, empty_allocation::<KIND>(payload));
    deliver::<D>(s, value)
}

/// The value row of `KIND` (`heap_rows::families`' `Heap`): a string step, else an empty allocation.
#[inline(always)]
pub(super) fn run<const KIND: u8, const D: u8, const B: u8>(s: S, payload: usize) -> Out {
    match KIND {
        CHAR_CODE_AT_ROW => char_code_at_row::<D, B>(s, payload),
        PARSE_INT_ROW => parse_int_row::<D>(s, payload),
        _ => empty_row::<KIND, D>(s, payload),
    }
}
