//! The empty allocations of the heap rows: the kind's cursor is bumped, and the record of the bumped id gets
//! the template's two words.

use super::*;
use crate::layout::{NATIVE_OBJECT_LAYOUT, NATIVE_RECORD_CURSOR_LAYOUT};

/// The payload offsets one empty allocation kind reads (its cursor, record table and template) and the stride
/// of its records.
pub(super) struct EmptyKind {
    pub(super) cursor_at: usize,
    pub(super) records_at: usize,
    pub(super) record_size: usize,
    pub(super) tag: u64,
    pub(super) layout_at: usize,
    pub(super) words_at: usize,
}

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

/// The bump of an empty allocation of `kind`: while the cursor has a run left (`next < limit`) and the template
/// is captured, the cursor's `next` is bumped and the record of the bumped id gets the template's two words; the
/// destination (hole 0) takes the direct reference of that id. Every other case exits 0 with nothing written.
#[inline(always)]
// HAND-WRITTEN [fn:stencil_hand]
// Why: decides the empty allocation by hand, bumping the cursor and writing the record words itself.
// Delete by: the staged Allocate row (staged/ heap rows) emits this, with a cursor edge fact replacing the run checks.
pub(super) fn allocate<const D: u8>(s: S, payload: usize, kind: &EmptyKind) -> Out {
    let cursor = word_at(payload, kind.cursor_at) as usize;
    let records = word_at(payload, kind.records_at) as usize;
    let layout = word_at(payload, kind.layout_at);
    if cursor == 0 || records == 0 || layout == 0 {
        return Out::Exit(s);
    }
    let next = word32_at(cursor, NATIVE_RECORD_CURSOR_LAYOUT.next_offset);
    let limit = word32_at(cursor, NATIVE_RECORD_CURSOR_LAYOUT.limit_offset);
    if next >= limit {
        return Out::Exit(s);
    }
    let words = word_at(payload, kind.words_at);
    put_word32(
        cursor,
        NATIVE_RECORD_CURSOR_LAYOUT.next_offset,
        next.wrapping_add(1),
    );
    let record = records.wrapping_add((next as usize).wrapping_mul(kind.record_size));
    put_word64(record, NATIVE_OBJECT_LAYOUT.payload_offset, words);
    put_word32(record, NATIVE_OBJECT_LAYOUT.layout_offset, layout as u32);
    deliver::<D>(s, kind.tag | u64::from(next))
}
