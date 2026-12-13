//! The engine's one way to change what a lane record runs. Residual code is the interpreter
//! specialized to what a view knows; every change of it (a fused pair, a quickened form, a
//! retirement to the plain row, a superinstruction, a tier prologue) is a rewrite installed here,
//! the one holder of the engine's row authority (`RowAuthority`). A writer anywhere else in the
//! crate does not compile.

use super::*;
use super::case_chain::requicken_chain;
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

/// Switches the record at `ip` to `row` for the rest of its view's life, in the running lane's view
/// (`requicken_at` with the context's base). `cx` is the running lane's context and `ip` a record of its view.
#[inline(never)]
#[cold]
pub(super) fn requicken(cx: *mut LaneContext, ip: Ip, row: LaneRow) {
    // SAFETY: the running lane's context, whose base is the view's first record.
    unsafe { requicken_at((*cx).base, ip, row) };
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
pub(super) unsafe fn requicken_at(base: Ip, ip: Ip, row: LaneRow) {
    // SAFETY: `ip` comes from `LaneView::records`, whose records live in `UnsafeCell`s; the
    // lane runs on the view's thread, and no reference to the record's handler is live. A
    // header record a loop site holds keeps `loop_header_miss`, and the site the row.
    unsafe {
        let current = record_row(base, ip);
        if current.kind() == lane_row!(loop_header_miss).kind() {
            let site = header_site_in_lane(ip);
            (*site).header_row.set(row);
            return;
        }
        if loop_kernel::requicken_kernel(current, ip, row) || requicken_chain(current, ip, row) {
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
            live(base, ip, lane_row!(general_step_in_lane));
            return;
        }
        live(base, ip, trusted_this_handler(row));
    }
}
