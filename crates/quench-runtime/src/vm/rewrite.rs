//! The one way to change what a lane record runs: residual code is the interpreter specialized to
//! what a view knows, and every change of it (a fused pair, a quickened form, a retirement to the
//! plain row, a tier prologue) is a rewrite installed here. The record writers are private to the
//! `vm` module (`RecordDraft::set_row`, `SpecializedRegion::set_row`, `set_record_row`,
//! `LaneInstruction::set_detached_handler`, `ProgramStore::rewrite_lane_rows`, the loop site's
//! `HeaderRow`), so a row written anywhere outside this module's entries does not compile. The row
//! a rewrite installs is a combinator (`LaneRow::kind` is its `quench_rows::RowImage`).
//! Every entry takes the `Rule` that justifies the change.

use crate::vm::engine_types::{
    Ip, LaneInstruction, LaneRow, LaneView, LoopSite, RecordDraft, RowKind, SpecializedRegion,
};
use crate::vm::program_store::ProgramStore;

/// Why a record's row changes. Each rewrite names the rule that justified it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A fact proved at an edge selects the row: the record quickens to the form that fact admits.
    Quicken,
    /// A fact the record ran on was refused: the record widens to a more general row.
    Widen,
    /// A record and its neighbour take one fused row (`FUSED_ROWS`, the fused passes).
    Fuse,
    /// A dependency of the row changed (a loop site retired, a prologue restored, a speculation
    /// withdrawn, a trust or a name's scope went): the row goes back to the one that holds without it.
    Retire,
    /// A fresh view or body installs its rows (a derivation, a tier's publication, a loop's hold).
    Install,
}

/// Gives a record of a view being derived `row`, justified by `_rule`.
#[inline(always)]
pub fn draft(record: &mut RecordDraft, row: LaneRow, _rule: Rule) {
    record.set_row(row);
}

/// Gives the record at `pc` of a derived view `row`, justified by `_rule`.
#[inline]
pub fn region(records: &SpecializedRegion, pc: usize, row: LaneRow, _rule: Rule) {
    records.set_row(pc, row);
}

/// Gives the record at `ip`, in the view whose first record is `base`, `row`, justified by `_rule`.
///
/// # Safety
/// `base` is the first record of the view holding `ip`; the lane runs on the view's thread and
/// no reference to the record's handler is live.
#[inline(always)]
pub unsafe fn live(base: Ip, ip: Ip, row: LaneRow, _rule: Rule) {
    // SAFETY: the function's contract.
    unsafe { crate::vm::engine_types::set_record_row(base, ip, row) };
}

/// Resets the field hint of the record at `pc` of `view` to generic, justified by `_rule`.
#[inline]
pub fn field_hint(view: &LaneView, pc: u32, _rule: Rule) {
    view.reset_field_hint(pc);
}

/// Gives a record outside every view (a tier prologue, a callback trampoline's) `handler`,
/// justified by `_rule`.
#[inline]
pub fn detached(record: &mut LaneInstruction, handler: *const (), _rule: Rule) {
    record.set_detached_handler(handler);
}

/// Gives every record of every lane view of `programs` the row `map` names for its kind, justified by
/// `rule`, which the views' records carry down to the writer.
pub fn every_view(
    programs: &ProgramStore,
    map: &impl Fn(RowKind) -> Option<LaneRow>,
    rule: Rule,
) {
    programs.rewrite_lane_rows(map, rule);
}

/// Gives the held header row of a loop site `row` (`LaneRow::NONE` holds none), justified by `_rule`.
#[inline]
pub fn loop_header(site: &LoopSite, row: LaneRow, _rule: Rule) {
    site.header_row.set(row);
}

/// Takes the header row a loop site holds, leaving it none, justified by `_rule`.
#[inline]
pub fn loop_header_take(site: &LoopSite, _rule: Rule) -> LaneRow {
    site.header_row.replace(LaneRow::NONE)
}
