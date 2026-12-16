//! The one way to change what a lane record runs: residual code is the interpreter specialized to
//! what a view knows, and every change of it (a fused pair, a quickened form, a retirement to the
//! plain row, a tier prologue) is a rewrite installed here. The record writers are private to the
//! `vm` module (`RecordDraft::set_row`, `SpecializedRegion::set_row`, `set_record_row`,
//! `LaneInstruction::set_detached_handler`, `ProgramStore::rewrite_lane_rows`, the loop site's
//! `HeaderRow`), so a row written anywhere outside this module's entries does not compile. The row
//! a rewrite installs is a combinator (`LaneRow::kind` is its `quench_rows::RowImage`).
//! Every entry is typed by its `RuleSite`: the facts the rewrite assumes (`Needs`) must be discharged
//! as an `Assumes` token, which an unconditional rewrite takes as `Assumes::NONE`.

use quench_rows::guard::{Assumes, Cons, Discharge, IntKind, Nil, Operands};

use crate::vm::engine_types::{
    Ip, LaneInstruction, LaneRow, LaneView, LoopSite, RecordDraft, RowKind, SpecializedRegion,
};
use crate::vm::program_store::ProgramStore;

/// A rewrite's site as a type: the facts it assumes. A rewrite that depends on a proven fact names that
/// set; an unconditional one names `Nil`.
pub trait RuleSite {
    /// `Copy` so one token serves every record a rewrite walks (`Assumes` derives `Copy` over its set).
    type Needs: Discharge + Copy;
}

/// A fact proved at an edge selects the row: the record quickens to the form that fact admits.
pub struct Quicken;
/// A record quickens to an operator row whose operand kinds its site observed (`SiteFact::Operands`).
pub struct QuickenOperands;
/// A fact the record ran on was refused: the record widens to a more general row.
pub struct Widen;
/// A record quickens to a row whose operands the int32 solve proves int32 (`SiteFact::IntKinds`): the row reads
/// them untagged.
pub struct QuickenIntKinds;
/// A record and its neighbour take one fused row (`FUSED_ROWS`, the fused passes).
pub struct Fuse;
/// A dependency of the row changed (a loop site retired, a prologue restored, a speculation withdrawn,
/// a trust or a name's scope went): the row goes back to the one that holds without it.
pub struct Retire;
/// A fresh view or body installs its rows (a derivation, a tier's publication, a loop's hold).
pub struct Install;
/// A record's own row switch (`requicken`): its facts select the outcome, and no proven fact is assumed.
pub struct Switch;

impl RuleSite for Quicken {
    type Needs = Nil;
}
impl RuleSite for QuickenOperands {
    type Needs = Cons<Operands, Nil>;
}
impl RuleSite for QuickenIntKinds {
    type Needs = Cons<IntKind, Nil>;
}
impl RuleSite for Widen {
    type Needs = Nil;
}
impl RuleSite for Fuse {
    type Needs = Nil;
}
impl RuleSite for Retire {
    type Needs = Nil;
}
impl RuleSite for Install {
    type Needs = Nil;
}
impl RuleSite for Switch {
    type Needs = Nil;
}

/// Gives a record of a view being derived `row`, as the site `R` justifies.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn draft<R: RuleSite>(record: &mut RecordDraft, row: LaneRow, _assumed: Assumes<R::Needs>) {
    record.set_row(row);
}

/// Gives the record at `pc` of a derived view `row`, as the site `R` justifies.
#[inline]
pub fn region<R: RuleSite>(records: &SpecializedRegion, pc: usize, row: LaneRow, _assumed: Assumes<R::Needs>) {
    records.set_row(pc, row);
}

/// Gives the record at `ip`, in the view whose first record is `base`, `row`, as the site `R` justifies.
///
/// # Safety
/// `base` is the first record of the view holding `ip`; the lane runs on the view's thread and
/// no reference to the record's handler is live.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn live<R: RuleSite>(base: Ip, ip: Ip, row: LaneRow, _assumed: Assumes<R::Needs>) {
    // SAFETY: the function's contract.
    unsafe { crate::vm::engine_types::set_record_row(base, ip, row) };
}

/// Resets the field hint of the record at `pc` of `view` to generic, as the site `R` justifies.
#[inline]
pub fn field_hint<R: RuleSite>(view: &LaneView, pc: u32, _assumed: Assumes<R::Needs>) {
    view.reset_field_hint(pc);
}

/// Gives a record outside every view (a tier prologue, a callback trampoline's) `handler`, as the site `R`
/// justifies.
#[inline]
pub fn detached<R: RuleSite>(record: &mut LaneInstruction, handler: *const (), _assumed: Assumes<R::Needs>) {
    record.set_detached_handler(handler);
}

/// Gives every record of every lane view of `programs` the row `map` names for its kind, as the site `R`
/// justifies.
pub fn every_view<R: RuleSite>(
    programs: &ProgramStore,
    map: &impl Fn(RowKind) -> Option<LaneRow>,
    assumed: Assumes<R::Needs>,
) {
    programs.rewrite_lane_rows::<R>(map, assumed);
}

/// Gives the held header row of a loop site `row` (`LaneRow::NONE` holds none), as the site `R` justifies.
#[inline]
pub fn loop_header<R: RuleSite>(site: &LoopSite, row: LaneRow, _assumed: Assumes<R::Needs>) {
    site.header_row.set(row);
}

/// Takes the header row a loop site holds, leaving it none, as the site `R` justifies.
#[inline]
pub fn loop_header_take<R: RuleSite>(site: &LoopSite, _assumed: Assumes<R::Needs>) -> LaneRow {
    site.header_row.replace(LaneRow::NONE)
}

/// The token of an unconditional rewrite: no fact is assumed, so no proof is needed.
pub const UNCONDITIONAL: Assumes<Nil> = Assumes::NONE;
