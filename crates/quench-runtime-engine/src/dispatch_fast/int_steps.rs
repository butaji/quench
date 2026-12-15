//! Comparison jumps the registers' int32 kinds prove (`int_kinds`) take their proven instance at load
//! (`prove_compare_jumps`), and what native code hands back that retires speculative kinds
//! (`native_handed_doubles`).
use super::quickening::{OPERAND_KINDS, PROGRAM_TEXT, SiteEdge};
use super::{LaneContext, LoopSite, int_kinds};
use crate::dispatch_fast::rewrite;
use quench_rows::Dep;
use quench_rows::guard::{Cons, IntKind, Nil};
use quench_rows::specialization::{Observation, Observed, SiteFact};
use quench_runtime::bytecode::Operand;
use quench_runtime::vm::engine_types::{LaneRow, LaneView, RecordDraft};

/// The bit of the left operand in a `SiteFact::IntKinds` set, and of the right operand.
const LEFT_BIT: u16 = 1;
const RIGHT_BIT: u16 = 1 << 1;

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
    edge: SiteEdge<'_>,
    constants: &[quench_runtime::value::Value],
    records: &mut [RecordDraft],
    kinds: &int_kinds::IntKinds,
    speculating: &mut Vec<(u32, LaneRow, LaneRow)>,
) {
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
        let reads_speculative = speculative(left) || speculative(right);
        if reads_speculative {
            speculating.push((pc as u32, proven_handler, formed));
        }
        let dependency = if reads_speculative { OPERAND_KINDS } else { PROGRAM_TEXT };
        let Some(observation) = int_observation(edge, pc, dependency, kinds, (left, right)) else {
            continue;
        };
        let Some(assumed) = observation.discharge::<Cons<IntKind, Nil>>() else {
            continue;
        };
        rewrite::draft::<rewrite::QuickenIntKinds>(record, proven_handler, assumed);
    }
}

/// The observation of the int32 facts `kinds` holds for the register operands `(left, right)` at `pc`, resting on
/// `dependency`: a `SiteFact::IntKinds` whose set names each register operand the kinds prove int32. `None` where
/// a register operand is not proven, so no row that reads it untagged is quickened.
pub(super) fn int_observation(
    edge: SiteEdge<'_>,
    pc: usize,
    dependency: Dep,
    kinds: &int_kinds::IntKinds,
    (left, right): (Operand, Operand),
) -> Option<Observation> {
    let (required_left, seen_left) = int_bit(kinds, pc, left, LEFT_BIT);
    let (required_right, seen_right) = int_bit(kinds, pc, right, RIGHT_BIT);
    edge.observe(
        pc,
        dependency,
        SiteFact::IntKinds(required_left | required_right),
        Observed::IntKinds(seen_left | seen_right),
    )
}

/// The bit `bit` of an operand's int32 set: required when the operand is a register, seen when the kinds prove it.
fn int_bit(kinds: &int_kinds::IntKinds, pc: usize, operand: Operand, bit: u16) -> (u16, u16) {
    match operand.register_index() {
        Some(register) => (bit, if kinds.proven(pc, register) { bit } else { 0 }),
        None => (0, 0),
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
