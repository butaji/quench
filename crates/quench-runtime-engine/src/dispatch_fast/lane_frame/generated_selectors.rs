//! Compile-time row and miss selectors for the partitioned `generated_row` shard families.

use super::*;

pub(crate) type OrdinaryStepFn<const ACC: u8> = fn(
    *mut LaneContext,
    Registers,
    crate::dispatch_fast::Ip,
    &LaneInstruction,
    Carried,
    Operation<u64, ()>,
    bool,
    bool,
) -> Step<u64, LaneControl>;

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_ordinary_literal<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
    _i: &LaneInstruction,
    view: Carried,
    operation: Operation<u64, ()>,
    _arithmetic: bool,
    _trust_this: bool,
) -> Step<u64, LaneControl> {
    literal_step::<OP, ACC, FLAG>(cx, r, ip, view, operation)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_ordinary_operator<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
    _i: &LaneInstruction,
    view: Carried,
    operation: Operation<u64, ()>,
    arithmetic: bool,
    _trust_this: bool,
) -> Step<u64, LaneControl> {
    operator_frame::<OP, ACC>(cx, r, ip, view, arithmetic).step::<OP>(operation)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_ordinary_generic<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
    i: &LaneInstruction,
    view: Carried,
    operation: Operation<u64, ()>,
    arithmetic: bool,
    trust_this: bool,
) -> Step<u64, LaneControl> {
    let mut stage = read_stage(cx);
    let mut frame = row_frame::<OP, ACC, FLAG>(cx, r, ip, i, view);
    frame.trust_this = trust_this;
    if const { is_notes_row::<OP, FLAG>() }
        && arithmetic
        && unsafe { crate::dispatch_fast::operand_feedback::collects_feedback(cx) }
    {
        frame.feedback = Some((cx, ip));
    }
    step_row::<OP, _>(&mut stage, &mut frame, operation)
}

/// Selects the ordinary row stepper at compile time so non-literal rows never instantiate
/// `literal_step` and non-operator rows never instantiate `operator_frame`.
pub(crate) const fn select_ordinary_step<const OP: u16, const ACC: u8, const FLAG: u8>()
-> OrdinaryStepFn<ACC> {
    let op = LaneFields::<OP, FLAG>::OPCODE;
    if literal_row(op) {
        step_ordinary_literal::<OP, ACC, FLAG>
    } else if operator_frame_row(op) {
        step_ordinary_operator::<OP, ACC>
    } else {
        step_ordinary_generic::<OP, ACC, FLAG>
    }
}

/// Selects an unresolved element row's miss handler in CTFE so `GetIndex` never instantiates
/// `set_index_miss` and `SetIndex` never evaluates unread `generated_row` rows on write paths.
pub(crate) const fn select_element_unresolved_miss<
    const OP: u16,
    const FLAG: u8,
    const TYPED: bool,
>() -> Result<Handler, LaneRow> {
    let op = LaneFields::<OP, FLAG>::OPCODE;
    let is_read = quench_runtime::staged::element_read_family(op);
    if FLAG == FLAG_SET && is_read {
        Ok(generated_row!(OP, ACC_NONE, FLAG_UNREAD, TYPED))
    } else if FLAG == FLAG_SET {
        Err(crate::dispatch_fast::element_protocol_row(false, TYPED))
    } else if is_read {
        Ok(get_index_miss_in_lane::<TYPED>)
    } else {
        Ok(set_index_miss::<TYPED>)
    }
}

pub(crate) const fn store_completed_tracked_row<
    const OP: u16,
    const FLAG: u8,
    const TYPED: bool,
>() -> Option<LaneRow> {
    if FLAG == FLAG_UNREAD {
        Some(lane_row!(generated_row; OP, ACC_NONE, crate::dispatch_fast::TRACKED_SITE, TYPED))
    } else {
        None
    }
}

pub(crate) const fn store_completed_narrow_row<
    const OP: u16,
    const FLAG: u8,
    const TYPED: bool,
>() -> Option<LaneRow> {
    if FLAG == FLAG_UNREAD {
        Some(lane_row!(generated_row; OP, ACC_NONE, crate::dispatch_fast::NARROW_SITE, TYPED))
    } else if FLAG == crate::dispatch_fast::NARROW_SITE {
        Some(lane_row!(generated_row; OP, ACC_NONE, FLAG_UNREAD, TYPED))
    } else {
        None
    }
}

pub(crate) const fn store_completed_cell_row<
    const OP: u16,
    const FLAG: u8,
    const TYPED: bool,
>() -> Option<LaneRow> {
    if FLAG == FLAG_UNREAD {
        Some(lane_row!(generated_row; OP, ACC_NONE, crate::dispatch_fast::CELL_STORE_SITE, TYPED))
    } else {
        None
    }
}

pub(crate) const fn store_completed_retire_row<
    const OP: u16,
    const FLAG: u8,
    const TYPED: bool,
>() -> Option<LaneRow> {
    if crate::dispatch_fast::store_formed_site(FLAG) {
        Some(lane_row!(generated_row; OP, ACC_NONE, FLAG_UNREAD, TYPED))
    } else {
        None
    }
}

pub(crate) const fn store_miss_requicken_row<
    const OP: u16,
    const FLAG: u8,
    const TYPED: bool,
>() -> Option<LaneRow> {
    if FLAG == crate::dispatch_fast::ADD_SITE {
        Some(lane_row!(generated_row; OP, ACC_NONE, crate::dispatch_fast::GENERAL_SITE, TYPED))
    } else if crate::dispatch_fast::store_formed_site(FLAG) {
        Some(lane_row!(generated_row; OP, ACC_NONE, FLAG_UNREAD, TYPED))
    } else if FLAG == FLAG_UNREAD {
        Some(lane_row!(generated_row; OP, ACC_NONE, crate::dispatch_fast::TRACKED_SITE, TYPED))
    } else {
        None
    }
}

pub(crate) const fn store_miss_target<const OP: u16, const FLAG: u8, const TYPED: bool>()
-> Handler {
    if FLAG == crate::dispatch_fast::ADD_SITE
        || FLAG == crate::dispatch_fast::GENERAL_SITE
        || FLAG == crate::dispatch_fast::POLY_SITE
    {
        general_step_in_lane
    } else if crate::dispatch_fast::store_formed_site(FLAG) {
        generated_row!(OP, ACC_NONE, FLAG_UNREAD, TYPED)
    } else if is_this_store_row::<OP, FLAG>() {
        crate::dispatch_fast::row_set_field_classify::<OP, true, TYPED>
    } else {
        crate::dispatch_fast::row_set_field_classify::<OP, false, TYPED>
    }
}
