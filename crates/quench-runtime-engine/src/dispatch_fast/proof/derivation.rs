//! Proving functions of derivation facts: each performs the engine's test and hands its answer to the edge, which
//! returns `Proven` only when the fact holds. Settling the operands' feedback is an action, not a fact: it returns
//! whether the feedback settled, and the row it installs is taken with `Why::INSTALL`.

use super::*;
use crate::dispatch_fast::*;
use quench_edge::{self as edge, ArgumentShape, Found, ObservedStoreTable, OneArgumentField, PlacedAllocation,
    TwoArgumentTable, prove_found};
use quench_runtime::staged::lifetime::Placement;
use quench_runtime::vm::allocation_forms::form_index;

/// Notes the operand pair and settles the record's feedback to `general` (`operand_feedback::form_noted`): whether the
/// feedback settled. An action, so the caller installs its row with `Why::INSTALL` where this returns true.
///
/// # Safety
/// As `note_unless_int32` and `form_noted`: `ip` is a record of the running view.
pub(crate) unsafe fn operands_settled(
    cx: *mut LaneContext,
    ip: Ip,
    operands: (Value, Value),
    result: Value,
    general: bool,
) -> bool {
    // SAFETY: the function's contract.
    let noted = unsafe { operand_feedback::note_unless_int32(cx, ip, operands, result) };
    // SAFETY: the function's contract.
    noted && unsafe { operand_feedback::form_noted(cx, ip, general) }
}

/// Settles the comparison jump's feedback to its non-general kinds (`operand_feedback::form_noted`): whether it settled.
///
/// # Safety
/// `ip` is a record of the running view.
pub(crate) unsafe fn compare_settled(cx: *mut LaneContext, ip: Ip) -> bool {
    // SAFETY: the function's contract.
    unsafe { operand_feedback::form_noted(cx, ip, false) }
}

/// `PlacedAllocation`: `kind` is the first form's kind, and the form `placement` names is returned.
pub(crate) fn placed_allocation(
    kind: RowKind,
    forms: [LaneRow; quench_runtime::vm::allocation_forms::ALLOCATION_FORMS],
    placement: Placement,
) -> Option<(LaneRow, Proven<PlacedAllocation>)> {
    let proof = edge::prove_placed_allocation(kind == forms[0].kind())?;
    Some((forms[form_index(placement)], proof))
}

/// `ObservedStore`: the site of the store at `i` observed the row `store_site_row` names.
pub(crate) fn observed_store<const OP: u16, const THIS: bool, const TYPED: bool>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<(LaneRow, Proven<Found<ObservedStoreTable>>)> {
    let row = store_and_loop_rows::store_site_row::<OP, THIS, TYPED>(cx, r, i);
    prove_found(i.c as u32, row)
}

/// The register slots of `own_bound_handlers` are read in pairs (the form and its twin).
const OWN_HANDLER_PAIR: usize = 2;

/// The kind of the record at `ip` of the view whose first record is `base`.
fn kind_in(base: Ip, ip: Ip) -> RowKind {
    // SAFETY: `ip` is a record of the view at `base`, as every caller here holds.
    unsafe { record_kind(base, ip) }
}

/// Whether the record at `ip` runs a callee field read of `own_bound_handlers`' register slots.
fn runs_callee_read(base: Ip, ip: Ip) -> bool {
    let kind = kind_in(base, ip);
    own_bound_handlers()[1..].iter().step_by(OWN_HANDLER_PAIR).any(|row| row.kind() == kind)
}

/// `OneArgumentField`: the one-argument call `call` takes its argument by the `Move` at `copy_ip` into its
/// window, and its callee by the field read at `field_ip`, the callee register's own read.
pub(crate) fn one_argument_field(
    base: Ip,
    call: &LaneInstruction,
    copy_ip: Ip,
    field_ip: Ip,
) -> Option<Proven<OneArgumentField>> {
    // SAFETY: both records are of the view at `base`, as the caller checked.
    let (copy, field) = unsafe { (&*copy_ip, &*field_ip) };
    let move_kind = lane_row!(generated_row; quench_runtime::bytecode::index::MOVE, ACC_NONE, FLAG_UNREAD, false).kind();
    edge::prove_one_argument_field(ArgumentShape {
        one_argument: ImmediateLayout::argument_count(call.imm()) == 1
            && ImmediateLayout::call_window_base(call.imm()) == copy.a,
        copies: kind_in(base, copy_ip) == move_kind,
        reads_callee: field.a == call.b && runs_callee_read(base, field_ip),
        distinct: copy.a != field.a,
    })
}

/// Whether the field read at `field_ip` is the two-argument call `call`'s callee, its register outside the call's
/// two-value window at `window`.
fn reads_callee_field(base: Ip, call: &LaneInstruction, field_ip: Ip, window: u16) -> bool {
    // SAFETY: the field record is of the view at `base`, as the caller checked.
    let field = unsafe { &*field_ip };
    field.a == call.b && field.a != window && field.a != window + 1 && runs_callee_read(base, field_ip)
}

/// `TwoArgumentField`: the two-argument call at `call_ip` takes its arguments by the `Move` at `first_ip` and the
/// `Move` or `LoadConst` at `second_ip`, and its callee by the field read at `field_ip`. The row returned is the
/// field read's, the constant-second form where the second argument is a constant.
pub(crate) fn two_argument_field(
    base: Ip,
    call_ip: Ip,
    second_ip: Ip,
    first_ip: Ip,
    field_ip: Ip,
) -> Option<(LaneRow, Proven<Found<TwoArgumentTable>>)> {
    // SAFETY: the records precede the call in the same view, as the caller checked.
    let (call, second, first) = unsafe { (&*call_ip, &*second_ip, &*first_ip) };
    let window = ImmediateLayout::call_window_base(call.imm());
    let copy_kind = lane_row!(generated_row; quench_runtime::bytecode::index::MOVE, ACC_NONE, FLAG_UNREAD, false).kind();
    let load_kind =
        lane_row!(generated_row; quench_runtime::bytecode::index::LOAD_CONST, ACC_NONE, FLAG_UNREAD, false).kind();
    let (first_kind, second_kind) = (kind_in(base, first_ip), kind_in(base, second_ip));
    let constant_second = second_kind == load_kind;
    let shaped = first_kind == copy_kind
        && (second_kind == copy_kind || constant_second)
        && first.a == window
        && second.a == window + 1;
    let applies = shaped && reads_callee_field(base, call, field_ip, window);
    let row = applies.then(|| {
        if constant_second {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL2_CONST_SITE, false)
        } else {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL2_SITE, false)
        }
    });
    prove_found(u32::from(window), row)
}
