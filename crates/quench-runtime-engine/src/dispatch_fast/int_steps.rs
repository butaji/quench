//! Comparison jumps the registers' int32 kinds prove (`int_kinds`) take their proven instance at load
//! (`prove_compare_jumps`), and what native code hands back that retires speculative kinds
//! (`native_handed_doubles`).
use super::{LaneContext, LoopSite, int_kinds};
use crate::dispatch_fast::rewrite;
use quench_runtime::vm::engine_types::{LaneRow, LaneView, RecordDraft};

/// The view of `site`'s function, where it has one.
fn site_view(cx: *mut LaneContext, site: &LoopSite) -> Option<&'static LaneView> {
    // SAFETY: the program's views outlive the lane run.
    unsafe { &*(*cx).views }
        .get(site.function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
}

/// The comparison jumps whose operands the int32 kinds prove (`lane_frame::proven_compare_jump`): each takes its proven
/// instance, which reads its register operands untagged. One that reads a speculative register is listed in
/// `speculating` with its formed instance (`LaneView::retire_int_speculation`), which it takes back once an update
/// overflows that register. A pair the kinds do not prove keeps its plain row, whose first run forms it
/// (`compare_jump_row`). Runs after fusion, so the fused runs keep the plain rows they were built on.
pub(super) fn prove_compare_jumps(
    constants: &[quench_runtime::value::Value],
    records: &mut [RecordDraft],
    kinds: &int_kinds::IntKinds,
    speculating: &mut Vec<(u32, LaneRow, LaneRow)>,
) {
    use quench_runtime::bytecode::Operand;
    for (pc, record) in records.iter_mut().enumerate() {
        let proven = |operand: Operand| {
            operand
                .register_index()
                .is_some_and(|register| kinds.proven(pc, register))
        };
        let speculative = |operand: Operand| {
            operand
                .register_index()
                .is_some_and(|register| kinds.speculating_at(pc, register))
        };
        let (left, right) = (Operand(record.b), Operand(record.c));
        let Some(((proven_handler, formed), proof)) =
            crate::dispatch_fast::proof::operands::prove_int32_compare(record, constants, proven)
        else {
            continue;
        };
        if speculative(left) || speculative(right) {
            speculating.push((pc as u32, proven_handler, formed));
        }
        rewrite::draft(record, proven_handler, crate::dispatch_fast::rewrite::Why::quicken(proof).rule());
    }
}

/// Whether `site`'s native code, ending at `exit`, handed back doubles (`admission::retire_after_native`): native frames it
/// left, or, short of a return, a register its view reads as `Speculative` that no longer holds an int32.
pub(crate) fn native_handed_doubles(
    cx: *mut LaneContext,
    site: &LoopSite,
    exit: crate::compiled::LaneExit,
    holds_int: impl Fn(u16) -> bool,
) -> bool {
    let stands = || {
        site_view(cx, site).is_some_and(|view| {
            view.speculative_registers
                .iter()
                .all(|register| holds_int(*register))
        })
    };
    (!matches!(exit, crate::compiled::LaneExit::Returned { .. }) && !stands())
        || super::native_frames::left_native_frames(cx)
}
