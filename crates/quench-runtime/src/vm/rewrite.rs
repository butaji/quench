//! The one way to change what a lane record runs: residual code is the interpreter specialized to
//! what a view knows, and every change of it (a fused pair, a quickened form, a retirement to the
//! plain row, a tier prologue) is a rewrite installed here. The record writers are private to this
//! crate (`RecordDraft::set_row`, `SpecializedRegion::set_row`, `set_record_row`,
//! `LaneInstruction::set_detached_handler`, `ProgramStore::rewrite_lane_rows`), so a row written
//! anywhere outside this module's entries does not compile. The row a rewrite installs is a
//! combinator (`LaneRow::kind` is its `quench_rows::RowImage`).

use crate::vm::engine_types::{
    Ip, LaneInstruction, LaneRow, RecordDraft, RowKind, SpecializedRegion,
};
use crate::vm::program_store::ProgramStore;

/// Gives a record of a view being derived `row`.
#[inline(always)]
pub fn draft(record: &mut RecordDraft, row: LaneRow) {
    record.set_row(row);
}

/// Gives the record at `pc` of a derived view `row`.
#[inline]
pub fn region(records: &SpecializedRegion, pc: usize, row: LaneRow) {
    records.set_row(pc, row);
}

/// Gives the record at `ip`, in the view whose first record is `base`, `row`.
///
/// # Safety
/// `base` is the first record of the view holding `ip`; the lane runs on the view's thread and
/// no reference to the record's handler is live.
#[inline(always)]
pub unsafe fn live(base: Ip, ip: Ip, row: LaneRow) {
    // SAFETY: the function's contract.
    unsafe { crate::vm::engine_types::set_record_row(base, ip, row) };
}

/// Gives a record outside every view (a tier prologue, a callback trampoline's) `handler`.
#[inline]
pub fn detached(record: &mut LaneInstruction, handler: *const ()) {
    record.set_detached_handler(handler);
}

/// Gives every record of every lane view of `programs` the row `map` names for its kind.
pub fn every_view(programs: &ProgramStore, map: &impl Fn(RowKind) -> Option<LaneRow>) {
    programs.rewrite_lane_rows(map);
}
