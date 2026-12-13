//! What a lane body's plan reads of its unit alone: its leaves, direct sites, entry and the
//! facts about its callees.

use super::*;
use crate::compiled::tier_policy::PRIOR_BYTECODES;

/// Whether `code` jumps backward: it has a loop, whose iterations repay any entry.
pub(crate) fn closes_loop(code: &[quench_runtime::bytecode::WideInstruction]) -> bool {
    code.iter().enumerate().any(|(pc, instruction)| {
        instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::JumpTarget
            && (instruction.imm() as usize) <= pc
    })
}

/// The work one entry of a body runs, which repays the entry's cost (`Priors::body_entry_ns`), a few
/// hundred instructions the lane's own run of a short leaf never pays: a loop, a call its code makes
/// natively, or length. Each tier reads it off what it has of the body (the bytecode before a plan,
/// the planned unit, the placed body); `amortizes` is the one rule over it.
#[derive(Clone, Copy)]
pub(crate) struct EntryWork {
    pub(crate) loops: bool,
    pub(crate) calls: bool,
    pub(crate) length: usize,
}

impl EntryWork {
    /// Whether the work repays an entry of `tier`'s body (`Tiers::amortizing_instructions`).
    pub(crate) fn amortizes(self, tiers: &Tiers, tier: crate::compiled::admission::Tier) -> bool {
        self.loops || self.calls || self.length >= tiers.amortizing_instructions(tier)
    }
}

/// Whether one entry of `unit` repays the body's entry cost (`EntryWork`): a loop, an inlined
/// call, a call of itself (its recursion runs natively inside the entry), or length, which counts
/// the inlined callees' instructions too, as they are in `unit.instructions`.
pub(crate) fn amortizes_entry(
    tiers: &Tiers,
    unit: &lane_unit::Unit,
    function: u32,
    direct: &[DirectCallee],
) -> bool {
    EntryWork {
        loops: closes_loop(&unit.instructions),
        calls: !unit.frames.is_empty() || calls_itself(direct, function),
        length: unit.instructions.len(),
    }
    .amortizes(tiers, tier_policy::body_tier_in_lane())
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
    caller: &crate::compiled::lane_interface::LaneView,
    length: u64,
    entries: u32,
    ir: usize,
) -> bool {
    super::tier_model::optimizes(
        tiers,
        &super::tier_model::Observed {
            length,
            loop_work: crate::compiled::lane_interface::lane_view_loop_work(caller),
            entries,
            ir,
        },
    )
}

/// The calls a plan keeps are its caller's facts and the demand for their callees' bodies: a
/// declined short callee warms again while the caller publishes at once, calling it through
/// its entry cell. A callee the plan inlines has no call of it to bind.
pub(crate) fn bind_callees(direct: &[DirectCallee], caller: &crate::compiled::lane_interface::LaneView) {
    for callee in direct {
        // SAFETY: a resolved target's view outlives its program.
        if let Some(view) = unsafe { callee.target.view.as_ref() } {
            crate::compiled::lane_interface::lane_view_note_caller(view, caller);
            crate::compiled::lane_interface::lane_view_demand_body(view);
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
            quench_runtime::test_support::repaying_length(priors, priors.body_share),
            48
        );
    }
}
