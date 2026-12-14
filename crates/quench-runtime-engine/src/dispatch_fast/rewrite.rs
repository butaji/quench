//! The engine's rewrites: the runtime's one rewrite entry (`quench_runtime::vm::rewrite`, whose
//! record writers are private to the runtime) and the requickening policy a running record takes.

use super::*;
pub(crate) use quench_runtime::vm::rewrite::{
    Rule, detached, draft, every_view, live, loop_header, loop_header_take, region,
};

/// Switches the record at `ip` to `row` for the rest of its view's life, in the running lane's view
/// (`requicken_at` with the context's base). `cx` is the running lane's context and `ip` a record of its view.
#[inline(never)]
#[cold]
pub(super) fn requicken(cx: *mut LaneContext, ip: Ip, row: LaneRow, rule: Rule) {
    // SAFETY: the running lane's context, whose base is the view's first record.
    unsafe { requicken_at((*cx).base, ip, row, rule) };
}

/// Switches the record at `ip` to `row` for the rest of its view's life: a one-way step of
/// the record's state machine, taken when an execution of the record shows the row it has
/// does not fit the site. Every row a record may switch between computes the same result.
/// `base` is the first record of the view `ip` belongs to, which holds the record's kind.
/// Out of line and cold: a record takes it once, and inlined into a row its tests and calls had
/// given the row's hot path a stack frame.
///
/// # Safety
/// `base` is the first record of the view holding `ip`, and `ip` is a record of it.
#[inline(never)]
#[cold]
pub(super) unsafe fn requicken_at(base: Ip, ip: Ip, row: LaneRow, rule: Rule) {
    // SAFETY: `ip` comes from `LaneView::records`, whose records live in `UnsafeCell`s; the
    // lane runs on the view's thread, and no reference to the record's handler is live. A
    // header record a loop site holds keeps `loop_header_miss`, and the site the row.
    unsafe {
        let current = record_row(base, ip);
        if current.kind() == lane_row!(loop_header_miss).kind() {
            let site = header_site_in_lane(ip);
            loop_header(&*site, row, rule);
            return;
        }
        // A record whose result carries flags keeps its edge's general step (`derive_lane_view`).
        if current.kind() == lane_row!(general_step_in_lane).kind()
            && (*ip).a & !quench_runtime::bytecode::REGISTER_MASK != 0
        {
            return;
        }
        // A numeric local target's row (`FLAG_LOCAL_RESULT`) is the only row that reads such an `a`: any other
        // row the record would take is the general step.
        if is_local_result_row(current.kind()) && !is_local_result_row(row.kind()) {
            live(base, ip, lane_row!(general_step_in_lane), Rule::Widen);
            return;
        }
        live(base, ip, trusted_this_handler(row), rule);
    }
}
