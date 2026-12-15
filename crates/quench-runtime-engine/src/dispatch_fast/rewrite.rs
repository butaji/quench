//! The engine's rewrites: the runtime's one rewrite entry (`quench_runtime::vm::rewrite`, whose
//! record writers are private to the runtime) and the requickening policy a running record takes.

use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::helpers::requicken::{LaneRecord, Requicken};
use quench_runtime::vm::rewrite::{self as runtime, Fuse, Install, Quicken, Retire, Widen};
pub(crate) use super::proof::{Rule, Why};

/// Each rule's entry of the runtime's rewrite. Every rule's `RuleSite` assumes nothing (`Needs = Nil`),
/// so each takes `Assumes::NONE`.
macro_rules! by_rule {
    ($rule:expr, $entry:ident($($arg:expr),*)) => {
        match $rule {
            Rule::Quicken => runtime::$entry::<Quicken>($($arg,)* quench_rows::guard::Assumes::NONE),
            Rule::Widen => runtime::$entry::<Widen>($($arg,)* quench_rows::guard::Assumes::NONE),
            Rule::Fuse => runtime::$entry::<Fuse>($($arg,)* quench_rows::guard::Assumes::NONE),
            Rule::Retire => runtime::$entry::<Retire>($($arg,)* quench_rows::guard::Assumes::NONE),
            Rule::Install => runtime::$entry::<Install>($($arg,)* quench_rows::guard::Assumes::NONE),
        }
    };
}

/// Gives a record of a view being derived `row`, as `rule` justifies.
pub(crate) fn draft(record: &mut quench_runtime::vm::engine_types::RecordDraft, row: quench_runtime::vm::engine_types::LaneRow, rule: Rule) {
    by_rule!(rule, draft(record, row))
}

/// Sets the detached handler of an instruction, as `rule` justifies.
pub(crate) fn detached(record: &mut quench_runtime::vm::engine_types::LaneInstruction, handler: *const (), rule: Rule) {
    by_rule!(rule, detached(record, handler))
}

/// Sets the record at `ip` to `row` in a view, as `rule` justifies.
///
/// # Safety
/// As `quench_runtime::vm::rewrite::live`.
pub(crate) unsafe fn live(base: quench_runtime::vm::engine_types::Ip, ip: quench_runtime::vm::engine_types::Ip, row: quench_runtime::vm::engine_types::LaneRow, rule: Rule) {
    // SAFETY: forwarded from the caller's contract.
    unsafe { by_rule!(rule, live(base, ip, row)) }
}

/// Sets a loop site's header row, as `rule` justifies.
pub(crate) fn loop_header(site: &quench_runtime::vm::engine_types::LoopSite, row: quench_runtime::vm::engine_types::LaneRow, rule: Rule) {
    by_rule!(rule, loop_header(site, row))
}

/// Takes a loop site's header row, as `rule` justifies.
pub(crate) fn loop_header_take(site: &quench_runtime::vm::engine_types::LoopSite, rule: Rule) -> quench_runtime::vm::engine_types::LaneRow {
    by_rule!(rule, loop_header_take(site))
}

/// Switches the record at `ip` to `row` for the rest of its view's life, in the running lane's view
/// (`requicken_at` with the context's base). `cx` is the running lane's context and `ip` a record of its view.
#[inline(never)]
#[cold]
pub(super) fn requicken(cx: *mut LaneContext, ip: Ip, row: LaneRow, why: Why) {
    // SAFETY: the running lane's context, whose base is the view's first record.
    unsafe { requicken_at((*cx).base, ip, row, why) };
}

/// Switches the record at `ip` to `row` for the rest of its view's life: a one-way step of
/// the record's state machine, taken when an execution of the record shows the row it has
/// does not fit the site. Every row a record may switch between computes the same result.
/// `base` is the first record of the view `ip` belongs to, which holds the record's kind.
/// The switch itself is the staged `Requicken` row of the interpreter (`staged::helpers::requicken`).
///
/// # Safety
/// `base` is the first record of the view holding `ip`, and `ip` is a record of it.
#[inline(never)]
#[cold]
pub(super) unsafe fn requicken_at(base: Ip, ip: Ip, row: LaneRow, why: Why) {
    // SAFETY: the function's contract.
    let record = unsafe { LaneRecord::new(base, ip, lane_row!(general_step_in_lane), trusted_rows()) };
    let _ = Concrete::new().requicken(record, row, why.rule(), ());
}

/// Sets the record at `pc` of a specialized region to `row`, as `rule` justifies.
pub(crate) fn region(records: &quench_runtime::vm::engine_types::SpecializedRegion, pc: usize, row: quench_runtime::vm::engine_types::LaneRow, rule: Rule) {
    by_rule!(rule, region(records, pc, row))
}

/// Re-forms every record of every view that `map` gives a row to, as `rule` justifies.
pub(crate) fn every_view(
    programs: &quench_runtime::vm::program_store::ProgramStore,
    map: &impl Fn(quench_runtime::vm::engine_types::RowKind) -> Option<quench_runtime::vm::engine_types::LaneRow>,
    rule: Rule,
) {
    by_rule!(rule, every_view(programs, map))
}
