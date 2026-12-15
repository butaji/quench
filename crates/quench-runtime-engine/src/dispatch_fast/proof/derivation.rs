//! Proving functions of derivation facts: each performs the test that establishes its fact and returns
//! `Proved` only when it holds.

use super::*;
use crate::dispatch_fast::*;
use quench_runtime::staged::lifetime::Placement;
use quench_runtime::vm::allocation_forms::form_index;

/// The operands' kinds are settled to the form's general kind (`operand_feedback::form_noted`).
#[derive(Clone, Copy)]
pub(crate) struct OperandsSettled;
impl Fact for OperandsSettled {}

/// `OperandsSettled`: the operand pair is noted, and the feedback of the record at `ip` settles to `general`.
///
/// # Safety
/// As `note_unless_int32` and `form_noted`: `ip` is a record of the running view.
pub(crate) unsafe fn operands_settled(
    cx: *mut LaneContext,
    ip: Ip,
    operands: (Value, Value),
    result: Value,
    general: bool,
) -> Option<Proved<OperandsSettled>> {
    // SAFETY: the function's contract.
    let noted = unsafe { operand_feedback::note_unless_int32(cx, ip, operands, result) };
    // SAFETY: the function's contract.
    (noted && unsafe { operand_feedback::form_noted(cx, ip, general) }).then(Proved::holds)
}

/// The comparison jump's feedback is settled (`operand_feedback::form_noted`, not any kind).
#[derive(Clone, Copy)]
pub(crate) struct CompareSettled;
impl Fact for CompareSettled {}

/// `CompareSettled`: the feedback of the comparison record at `ip` settles to its non-general kinds.
///
/// # Safety
/// `ip` is a record of the running view.
pub(crate) unsafe fn compare_settled(cx: *mut LaneContext, ip: Ip) -> Option<Proved<CompareSettled>> {
    // SAFETY: the function's contract.
    (unsafe { operand_feedback::form_noted(cx, ip, false) }).then(Proved::holds)
}

/// An allocation record is in its unplaced form, and the placement of its pc names the form taken.
#[derive(Clone, Copy)]
pub(crate) struct PlacedAllocation;
impl Fact for PlacedAllocation {}

/// `PlacedAllocation`: `kind` is the first form's kind, and the form `placement` names is returned.
pub(crate) fn placed_allocation(
    kind: RowKind,
    forms: [LaneRow; quench_runtime::vm::allocation_forms::ALLOCATION_FORMS],
    placement: Placement,
) -> Option<(LaneRow, Proved<PlacedAllocation>)> {
    if kind != forms[0].kind() {
        return None;
    }
    Some((forms[form_index(placement)], Proved::holds()))
}

/// A store's site observed a row it moves its record to (`store_site_row`).
#[derive(Clone, Copy)]
pub(crate) struct ObservedStore;
impl Fact for ObservedStore {}

/// `ObservedStore`: the site of the store at `i` observed the row `store_site_row` names.
pub(crate) fn observed_store<const OP: u16, const THIS: bool, const TYPED: bool>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<(LaneRow, Proved<ObservedStore>)> {
    let row = store_and_loop_rows::store_site_row::<OP, THIS, TYPED>(cx, r, i)?;
    Some((row, Proved::holds()))
}

/// A one-argument Math call's argument and callee are the shape its field read takes.
#[derive(Clone, Copy)]
pub(crate) struct OneArgumentField;
impl Fact for OneArgumentField {}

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
) -> Option<Proved<OneArgumentField>> {
    // SAFETY: both records are of the view at `base`, as the caller checked.
    let (copy, field) = unsafe { (&*copy_ip, &*field_ip) };
    let one_argument = ImmediateLayout::argument_count(call.imm()) == 1
        && ImmediateLayout::call_window_base(call.imm()) == copy.a;
    let move_kind = lane_row!(generated_row; quench_runtime::staged::MOVE_ROW, ACC_NONE, FLAG_UNREAD, false)
        .kind();
    let copies = kind_in(base, copy_ip) == move_kind;
    let reads_callee = field.a == call.b && runs_callee_read(base, field_ip);
    (one_argument && copies && reads_callee && copy.a != field.a).then(Proved::holds)
}

/// A two-argument Math call's field read: its arguments are the `Move`s (or a `LoadConst`) into its window.
#[derive(Clone, Copy)]
pub(crate) struct TwoArgumentField;
impl Fact for TwoArgumentField {}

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
) -> Option<(LaneRow, Proved<TwoArgumentField>)> {
    // SAFETY: the records precede the call in the same view, as the caller checked.
    let (call, second, first) = unsafe { (&*call_ip, &*second_ip, &*first_ip) };
    let window = ImmediateLayout::call_window_base(call.imm());
    let copy_kind = lane_row!(generated_row; quench_runtime::staged::MOVE_ROW, ACC_NONE, FLAG_UNREAD, false)
        .kind();
    let load_kind =
        lane_row!(generated_row; quench_runtime::staged::LOAD_CONST_ROW, ACC_NONE, FLAG_UNREAD, false)
            .kind();
    let (first_kind, second_kind) = (kind_in(base, first_ip), kind_in(base, second_ip));
    let constant_second = second_kind == load_kind;
    let shaped = first_kind == copy_kind
        && (second_kind == copy_kind || constant_second)
        && first.a == window
        && second.a == window + 1;
    if !(shaped && reads_callee_field(base, call, field_ip, window)) {
        return None;
    }
    let row = if constant_second {
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL2_CONST_SITE, false)
    } else {
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL2_SITE, false)
    };
    Some((row, Proved::holds()))
}
