//! The bump allocation every tier shares: a record family's cursor run (`RecordCursor`, read
//! through `NATIVE_RECORD_CURSOR_LAYOUT`) hands out its next id while the run lasts. The heap's
//! own allocation (`RecordSpace::cursor_take`) runs it over the concrete stage, and the u-jit's
//! templated allocation (`lane_region::frame_calls::allocate_template`) emits it.

use super::region::Region;
use super::stage::{Family, id_of_index};
use super::{ArenaStage, Stage};
use crate::heap::{NATIVE_OBJECT_LAYOUT as OBJECT, NATIVE_RECORD_CURSOR_LAYOUT as CURSOR};

/// The cursor at `cursor`'s next id and whether its run still has it.
#[inline]
fn cursor_next<S: Stage>(stage: &mut S, cursor: S::Word) -> (S::Word, S::Cond) {
    let next = stage.load_u32(
        Region::HeapMeta.mutable(),
        cursor,
        CURSOR.next_offset as i32,
    );
    let limit = stage.load_u32(
        Region::HeapMeta.mutable(),
        cursor,
        CURSOR.limit_offset as i32,
    );
    let room = stage.ult(next, limit);
    (next, room)
}

/// Moves the cursor at `cursor` past `next`, the id it just handed out.
#[inline]
fn cursor_bump<S: Stage>(stage: &mut S, cursor: S::Word, next: S::Word) {
    let bumped = stage.add_imm(next, 1u64);
    stage.store_u32(
        Region::HeapMeta.mutable(),
        cursor,
        CURSOR.next_offset as i32,
        bumped,
    );
}

/// The next id of the cursor run at `cursor`, bumped; a spent run leaves at `miss` (the refill is
/// the allocator's slow path).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn cursor_take<S: Stage>(stage: &mut S, cursor: S::Word, miss: S::Miss) -> Option<S::Word> {
    let (next, room) = cursor_next(stage, cursor);
    stage.guard(room, miss)?;
    cursor_bump(stage, cursor, next);
    Some(next)
}

/// Where a bump record keeps a collected heap's size class (`aot::replay_support::collector::Bump`): the byte offsets
/// of the mask that is all ones while a region is open (which sends every allocation to the region arena) and zero
/// otherwise, and of the class's cursor and end.
#[derive(Clone, Copy)]
pub struct CellRun {
    pub open: i32,
    pub cursor: i32,
    pub end: i32,
}

/// The next cell of the class `run` names in the bump record at `record`, and whether a site may take it in line: the
/// cursor masked by `open`, which is below no end while a region is open, is below its run's end. Where it may not,
/// the site calls the bump row, whose answer is the same cell where the record holds one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn cell_next<S: Stage>(stage: &mut S, record: S::Word, run: CellRun) -> (S::Word, S::Cond) {
    let open = stage.load_u64(Region::HeapMeta.mutable(), record, run.open);
    let cell = stage.load_u64(Region::HeapMeta.mutable(), record, run.cursor);
    let end = stage.load_u64(Region::HeapMeta.mutable(), record, run.end);
    let masked = stage.or(cell, open);
    (cell, stage.ult(masked, end))
}

/// Moves the cursor of `run` in the bump record at `record` past `cell`, the cell of `size` bytes just taken.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn cell_bump<S: Stage>(stage: &mut S, record: S::Word, run: CellRun, cell: S::Word, size: u64) {
    let next = stage.add_imm(cell, size);
    stage.store_u64(Region::HeapMeta.mutable(), record, run.cursor, next);
}

/// What a templated allocation writes: the template's layout id (0 where the site has no template
/// yet), its payload word and its tag. The record it fills is the one `F` names by the bumped id.
#[derive(Clone, Copy)]
pub struct Template<W> {
    pub layout: W,
    pub words: W,
    pub tag: u64,
}

/// A templated record of family `F` from the cursor run at `cursor`: its payload word and layout
/// written, answered as the tagged value. A spent run or a site with no template leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn bump_record<S: ArenaStage, F: Family>(
    stage: &mut S,
    cursor: S::Word,
    template: Template<S::Word>,
    miss: S::Miss,
) -> Option<S::Word> {
    let (next, room) = cursor_next(stage, cursor);
    let templated = stage.ne_imm(template.layout, 0u64);
    let inline = stage.all(room, templated);
    stage.guard(inline, miss)?;
    cursor_bump(stage, cursor, next);
    let record = id_of_index::<_, F>(next).resolve(stage);
    stage.store_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
        template.words,
    );
    stage.store_u32(
        Region::ShapeWord.mutable(),
        record,
        OBJECT.layout_offset as i32,
        template.layout,
    );
    Some(stage.or_imm(next, template.tag))
}
