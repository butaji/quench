//! What a lane body's plan reads of its unit alone: its leaves, direct sites, entry and the
//! facts about its callees.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// Whether `code` jumps backward: it has a loop, whose iterations repay any entry.
pub(crate) fn closes_loop(code: &[quench_runtime::bytecode::WideInstruction]) -> bool {
    code.iter().enumerate().any(|(pc, instruction)| {
        instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::JumpTarget
            && (instruction.imm() as usize) <= pc
    })
}

/// Whether one entry of `unit` repays the body's entry cost (`Priors::body_entry_ns`): the one
/// such predicate, shared by every compile gate and by the published method. A body has work
/// that amortizes an entry, which costs a few hundred instructions the lane's own run of a short
/// leaf never pays: a loop, an inlined call, a call of itself (its recursion runs natively inside
/// the entry), or length (`Tiers::amortizing_instructions`, which counts the inlined callees'
/// instructions too, as they are in `unit.instructions`).
pub(crate) fn amortizes_entry(
    tiers: &Tiers,
    unit: &lane_unit::Unit,
    function: u32,
    direct: &[DirectCallee],
) -> bool {
    closes_loop(&unit.instructions)
        || !unit.frames.is_empty()
        || calls_itself(direct, function)
        || unit.instructions.len()
            >= tiers.amortizing_instructions(tier_policy::body_tier_in_lane())
}

/// Whether a body of `function` calls itself directly: one entry then runs a native call tree
/// rather than one straight line, as a loop does. Recursion through other functions is
/// `recursion_cycle`'s.
fn calls_itself(direct: &[DirectCallee], function: u32) -> bool {
    direct
        .iter()
        .any(|callee| callee.target.function == function)
}

/// Whether `caller`'s body, compiled quick from a plan of `ir` instructions, moves to an
/// optimizing compile now that it has run `entries` times (`tier_model::optimizes`).
pub(crate) fn optimizes_quick_body(
    tiers: &Tiers,
    caller: &crate::dispatch_fast::LaneView,
    length: u64,
    entries: u32,
    ir: usize,
) -> bool {
    super::tier_model::optimizes(
        tiers,
        &super::tier_model::Observed {
            length,
            loop_work: caller.loop_work(),
            entries,
            region_runs: caller.region_runs(),
            ir,
            recursive: false,
        },
    )
}

/// Whether `caller`'s b-jit body, which the default mode started it on, moves to u-jit now that it has
/// completed `entries` runs, its function `length` bytecodes long and of `ir` estimated IR (`tier_model::promotes`).
pub(crate) fn promotes_base_body(
    tiers: &Tiers,
    caller: &crate::dispatch_fast::LaneView,
    length: u64,
    entries: u32,
    ir: usize,
) -> bool {
    super::tier_model::promotes(
        tiers,
        &super::tier_model::Observed {
            length,
            loop_work: caller.loop_work(),
            entries,
            region_runs: caller.region_runs(),
            ir,
            recursive: false,
        },
    )
}

/// The calls a plan keeps are its caller's facts and the demand for their callees' bodies: a
/// declined short callee warms again while the caller publishes at once, calling it through
/// its entry cell. A callee the plan inlines has no call of it to bind.
pub(crate) fn bind_callees(direct: &[DirectCallee], caller: &crate::dispatch_fast::LaneView) {
    for callee in direct {
        // SAFETY: a resolved target's view outlives its program.
        if let Some(view) = unsafe { callee.target.view.as_ref() } {
            view.note_caller(caller);
            view.demand_body();
        }
    }
}

/// What a u-jit compile lowers: a lane body (its unit's bytecodes) or a loop region (its loop's span).
#[derive(Clone, Copy)]
pub(crate) enum Lowers {
    Body,
    Region,
}

/// The IR instructions and bytecodes of the u-jit compiles so far, per `Lowers` (`note_lane_compile`).
static COMPILED: [[std::sync::atomic::AtomicU64; 2]; 2] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; 2];

/// The bytecodes of evidence the prior `Loops::ir_per_bytecode` counts as, against the compiles' measured ratio.
const PRIOR_BYTECODES: u64 = 256;

/// The IR a lane body of `bytecodes` unit instructions lowers to before its plan: the measured ratio of the
/// compiles so far, the prior weighing `PRIOR_BYTECODES` (bodies lowered 85-108 IR per bytecode against the
/// prior's 8 on the data-structure suite, so their compiles were priced at a tenth).
pub(crate) fn unplanned_ir(loops: &tier_policy::Loops, bytecodes: u64) -> usize {
    usize::try_from(bytecodes.saturating_mul(measured_ir_per_bytecode(loops, Lowers::Body)))
        .unwrap_or(usize::MAX)
}

/// `unplanned_ir`'s IR per bytecode, for compiles of `lowers`.
pub(crate) fn measured_ir_per_bytecode(loops: &tier_policy::Loops, lowers: Lowers) -> u64 {
    let [ir, seen] = COMPILED[lowers as usize]
        .each_ref()
        .map(|count| count.load(std::sync::atomic::Ordering::Relaxed));
    ((PRIOR_BYTECODES * loops.ir_per_bytecode + ir) / (PRIOR_BYTECODES + seen)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_straight_line_unit_repays_its_entry_from_the_tier_length() {
        // The length threshold is `Tiers::amortizing_instructions`, checked per tier by
        // `tier_policy`'s `each_lane_body_tier_has_its_own_amortizing_length`.
        let priors = &tier_policy::TEST_PRIORS;
        assert_eq!(
            quench_runtime::test_support::repaying_length(&priors, priors.body_share),
            48
        );
    }
}
