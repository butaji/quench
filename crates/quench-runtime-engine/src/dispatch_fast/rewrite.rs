//! The engine's one way to change what a lane record runs. Residual code is the interpreter
//! specialized to what a view knows; every change of it (a fused pair, a quickened form, a
//! retirement to the plain row, a superinstruction, a tier prologue) is a rewrite installed here,
//! the one holder of the engine's row authority (`RowAuthority`). A writer anywhere else in the
//! crate does not compile.

use super::{Ip, LaneInstruction, LaneRow, RecordDraft, SpecializedRegion};
use quench_runtime::vm::engine_types::RowAuthority;

/// The engine's claim, the crate's one (`RowAuthority::claim`).
// SAFETY: this module is the engine's only claimer; every engine row change calls through it.
const AUTHORITY: RowAuthority = unsafe { RowAuthority::claim() };

/// Gives a record of a view being derived `row`.
#[inline(always)]
pub(crate) fn draft(record: &mut RecordDraft, row: LaneRow) {
    record.set_row(row, AUTHORITY);
}

/// Gives the record at `pc` of a derived view `row`.
#[inline]
pub(crate) fn region(records: &SpecializedRegion, pc: usize, row: LaneRow) {
    records.set_row(pc, row, AUTHORITY);
}

/// Gives the record at `ip`, in the view whose first record is `base`, `row`.
///
/// # Safety
/// `base` is the first record of the view holding `ip`; the lane runs on the view's thread and
/// no reference to the record's handler is live.
#[inline(always)]
pub(crate) unsafe fn live(base: Ip, ip: Ip, row: LaneRow) {
    // SAFETY: the function's contract.
    unsafe { quench_runtime::vm::engine_types::set_record_row(base, ip, row, AUTHORITY) };
}

/// Gives a record outside every view (a tier prologue, a callback trampoline's) `handler`.
#[inline]
pub(crate) fn detached(record: &mut LaneInstruction, handler: *const ()) {
    record.set_detached_handler(handler, AUTHORITY);
}

/// Gives every record of every lane view of `programs` the row `map` names for its kind.
pub(crate) fn every_view(
    programs: &quench_runtime::vm::program_store::ProgramStore,
    map: &impl Fn(super::RowKind) -> Option<LaneRow>,
) {
    programs.rewrite_lane_rows(map, AUTHORITY);
}
