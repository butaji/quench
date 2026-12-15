//! The engine's rewrites: the runtime's one rewrite entry (`quench_runtime::vm::rewrite`, whose
//! record writers are private to the runtime) and the requickening policy a running record takes.

use super::*;
use quench_rows::guard::{Assumes, FactSet};
use quench_runtime::staged::Concrete;
use quench_runtime::staged::helpers::requicken::{LaneRecord, Requicken};
pub(crate) use quench_runtime::vm::rewrite::{
    Fuse, Install, Quicken, QuickenIntKinds, QuickenOperands, Retire, UNCONDITIONAL, detached, draft, every_view, live,
    loop_header, loop_header_take, region,
};
pub(crate) use super::proof::Why;

/// Switches the record at `ip` to `row` for the rest of its view's life, in the running lane's view
/// (`requicken_at` with the context's base). `cx` is the running lane's context and `ip` a record of its view.
#[inline(never)]
#[cold]
pub(super) fn requicken(cx: *mut LaneContext, ip: Ip, row: LaneRow) {
    // SAFETY: the running lane's context, whose base is the view's first record.
    unsafe { requicken_at((*cx).base, ip, row, UNCONDITIONAL) };
}

/// Switches the record at `ip` to `row` for the rest of its view's life: a one-way step of
/// the record's state machine, taken when an execution of the record shows the row it has
/// does not fit the site. Every row a record may switch between computes the same result.
/// `base` is the first record of the view `ip` belongs to, which holds the record's kind.
/// The switch itself is the staged `Requicken` row of the interpreter (`staged::helpers::requicken`). `assumed` is
/// the token of the facts the row assumes: a typed switch takes the proof that discharges them, and a plain one
/// `UNCONDITIONAL`.
///
/// # Safety
/// `base` is the first record of the view holding `ip`, and `ip` is a record of it.
#[inline(never)]
#[cold]
pub(super) unsafe fn requicken_at<N: FactSet>(base: Ip, ip: Ip, row: LaneRow, assumed: Assumes<N>) {
    // SAFETY: the function's contract.
    let record = unsafe { LaneRecord::new(base, ip, lane_row!(general_step_in_lane), trusted_rows()) };
    let _ = Concrete::new(std::ptr::null()).requicken(record, row, assumed, ());
}
