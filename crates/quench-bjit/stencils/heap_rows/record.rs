//! The cursor and record words of the empty allocations: a `u32` cursor word read and written at its layout
//! offset, and the claim of the next record of an empty object or array run.

use super::*;
use crate::layout::{
    JS_STEP_ARRAY_CURSOR, JS_STEP_EMPTY_ARRAY_LAYOUT, JS_STEP_EMPTY_ARRAY_PAYLOAD,
    JS_STEP_EMPTY_OBJECT_LAYOUT, JS_STEP_EMPTY_OBJECT_PAYLOAD, JS_STEP_OBJECT_CURSOR,
    NATIVE_ARRAY_LAYOUT, NATIVE_OBJECT_LAYOUT, NATIVE_RECORD_CURSOR_LAYOUT,
};

/// A `u32` word of the record at `base + offset`: a cursor's `next` or `limit`.
#[inline(always)]
// HAND-WRITTEN [fn:stencil_hand]
// Why: reads a u32 cursor word at a layout offset by hand, outside any staged row.
// Delete by: a cursor word read as a staged record query (staged/ heap rows) fed by the layout replaces this raw read.
fn word32_at(base: usize, offset: usize) -> u32 {
    // SAFETY: a layout offset of a live cursor, read whole as `NATIVE_RECORD_CURSOR_LAYOUT` names it.
    unsafe { ((base.wrapping_add(offset)) as *const u32).read_unaligned() }
}

/// Writes a `u32` word of a cursor or record the run owns, before any safepoint.
#[inline(always)]
// HAND-WRITTEN [fn:stencil_hand]
// Why: writes a u32 cursor word by hand, deciding the cursor update outside the staged row.
// Delete by: the staged allocation row writes the cursor, so this raw store is deleted with it.
fn put_word32(base: usize, offset: usize, value: u32) {
    // SAFETY: a layout offset of a cursor or a fresh record of the run, which nothing else reads yet.
    unsafe { ((base.wrapping_add(offset)) as *mut u32).write_unaligned(value) }
}

/// Writes a `u64` word of a fresh record the run owns, before any safepoint.
#[inline(always)]
// HAND-WRITTEN [fn:stencil_hand]
// Why: writes a u64 record word by hand, deciding the fresh record layout inside the stencil.
// Delete by: the staged allocation row owns the record write; this raw store goes away with it.
fn put_word64(base: usize, offset: usize, value: u64) {
    // SAFETY: as `put_word32`.
    unsafe { ((base.wrapping_add(offset)) as *mut u64).write_unaligned(value) }
}

/// The payload offsets and record size of the empty run of kind `KIND`, in the order `claim_empty_record` reads them:
/// the cursor, the record table, the record size, the captured layout and the template words.
#[inline(always)]
fn empty_run_words<const KIND: u8>() -> (usize, usize, usize, usize, usize) {
    if KIND == EMPTY_OBJECT_ROW {
        (
            JS_STEP_OBJECT_CURSOR,
            JS_STEP_OBJECT_RECORD_BASE,
            NATIVE_OBJECT_LAYOUT.record_size,
            JS_STEP_EMPTY_OBJECT_LAYOUT,
            JS_STEP_EMPTY_OBJECT_PAYLOAD,
        )
    } else {
        (
            JS_STEP_ARRAY_CURSOR,
            JS_STEP_ARRAY_RECORD_BASE,
            NATIVE_ARRAY_LAYOUT.record_size,
            JS_STEP_EMPTY_ARRAY_LAYOUT,
            JS_STEP_EMPTY_ARRAY_PAYLOAD,
        )
    }
}

/// Claims the next record of the empty allocation run of kind `KIND`: while the run's cursor has a record left
/// (`next < limit`) and its template is captured, the cursor's `next` is bumped and the record of the bumped id gets
/// the template's two words. No occupancy is written: the run was occupied when it was claimed. Returns the claimed
/// id, or `None` where the run is spent or uncaptured, with nothing written. Nothing here can panic.
#[inline(always)]
pub(super) fn claim_empty_record<const KIND: u8>(payload: usize) -> Option<u32> {
    let (cursor_at, records_at, record_size, layout_at, words_at) = empty_run_words::<KIND>();
    let cursor = word_at(payload, cursor_at) as usize;
    let records = word_at(payload, records_at) as usize;
    let layout = word_at(payload, layout_at);
    if cursor == 0 || records == 0 || layout == 0 {
        return None;
    }
    let next = word32_at(cursor, NATIVE_RECORD_CURSOR_LAYOUT.next_offset);
    let limit = word32_at(cursor, NATIVE_RECORD_CURSOR_LAYOUT.limit_offset);
    if next >= limit {
        return None;
    }
    let words = word_at(payload, words_at);
    put_word32(
        cursor,
        NATIVE_RECORD_CURSOR_LAYOUT.next_offset,
        next.wrapping_add(1),
    );
    let record = records.wrapping_add((next as usize).wrapping_mul(record_size));
    put_word64(record, NATIVE_OBJECT_LAYOUT.payload_offset, words);
    put_word32(record, NATIVE_OBJECT_LAYOUT.layout_offset, layout as u32);
    Some(next)
}
