//! What a lane body's plan reads of its unit alone: its leaves, direct sites, entry and the
//! facts about its callees.

use super::*;
use crate::compiled::tier_policy::PRIOR_BYTECODES;
use quench_rows::depth::{Depth, DepthCap};

/// Whether `code` jumps backward: it has a loop, whose iterations repay any entry.
pub fn closes_loop(code: &[quench_runtime::bytecode::WideInstruction]) -> bool {
    code.iter().enumerate().any(|(pc, instruction)| {
        instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::JumpTarget
            && (instruction.imm() as usize) <= pc
    })
}

/// The work one entry of a body runs, which repays the entry's cost (`CostKind::BodyEntry`), a few
/// hundred instructions the lane's own run of a short leaf never pays: the bytecodes its loops run
/// per entry, a call its code makes natively, or length. Each tier reads it off what it has of the
/// body (the bytecode before a plan, the planned unit, the placed body, and the lane's measured
/// trips once the body has run); `amortizes` is the one rule over it.
#[derive(Clone, Copy)]
pub struct EntryWork {
    pub loop_work: LoopWork,
    pub calls: bool,
    pub length: usize,
}

/// The bytecodes one entry runs inside its loops.
#[derive(Clone, Copy)]
pub enum LoopWork {
    /// The body closes no loop.
    None,
    /// The body loops but no entry has run its loops yet: their trips may repay any entry.
    Unmeasured,
    /// The lane measured it: each loop's span times its mean trip, in a region or not (`LaneView::entry_loop_work`).
    Measured(u64),
}

impl LoopWork {
    /// The loop work of `code`, before any run measured it.
    pub fn of_code(loops: bool) -> Self {
        if loops { Self::Unmeasured } else { Self::None }
    }

    /// `self`, measured by the lane at `view` where the body loops.
    pub fn measured_at(self, view: &crate::compiled::lane_interface::LaneView) -> Self {
        match self {
            Self::None => Self::None,
            _ => Self::Measured(crate::compiled::lane_interface::lane_view_entry_loop_work(view)),
        }
    }

    fn bytecodes(self) -> u64 {
        match self {
            Self::None => 0,
            Self::Unmeasured => u64::MAX,
            Self::Measured(work) => work,
        }
    }
}

impl EntryWork {
    /// Whether the work repays an entry of `tier`'s body: its runs (the ops one entry executes, its length
    /// and its loops' bytecodes) reach the threshold from the interpreter to the tier's depth
    /// (`cost::next_depth`). A native call, or every compile admitted (`Tiers::admits_all`), forces the tier.
    /// Unmeasured loops saturate the runs: the tier wins.
    pub fn amortizes(self, tiers: &Tiers, tier: crate::compiled::admission::Tier) -> bool {
        if self.calls || tiers.admits_all {
            return true;
        }
        let runs = (self.length as u64).saturating_add(self.loop_work.bytecodes());
        let depth = super::tier_model::depth_of(tier);
        let (table, prices) = super::tier_model::pricing(&tiers.priors);
        quench_rows::cost::next_depth(&table, &prices, Depth::Zero, runs, DepthCap(depth)) == depth
    }
}

/// Whether one entry of `unit` repays the body's entry cost (`EntryWork`): a loop, an inlined
/// call, a call of itself (its recursion runs natively inside the entry), or length, which counts
/// the inlined callees' instructions too, as they are in `unit.instructions`.
pub fn amortizes_entry(
    tiers: &Tiers,
    unit: &lane_unit::Unit,
    function: u32,
    direct: &[DirectCallee],
) -> bool {
    EntryWork {
        loop_work: LoopWork::of_code(closes_loop(&unit.instructions)),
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
pub fn optimizes_quick_body(
    tiers: &Tiers,
    _caller: &crate::compiled::lane_interface::LaneView,
    _length: u64,
    entries: u32,
    _ir: usize,
    _memo: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
) -> bool {
    super::tier_model::optimizes(tiers, entries)
}

/// The calls a plan keeps are its caller's facts and the demand for their callees' bodies: a
/// declined short callee warms again while the caller publishes at once, calling it through
/// its entry cell. A callee the plan inlines has no call of it to bind.
pub fn bind_callees(direct: &[DirectCallee], caller: &crate::compiled::lane_interface::LaneView) {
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
pub enum Lowers {
    Body,
    Region,
}

/// The IR instructions and bytecodes of the u-jit compiles so far, per `Lowers` (`note_lane_compile`).
static COMPILED: [[std::sync::atomic::AtomicU64; 2]; 2] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; 2];

/// The IR a lane body of `bytecodes` unit instructions lowers to before its plan: the measured ratio of the
/// compiles so far, the prior weighing `PRIOR_BYTECODES` (bodies lowered 85-108 IR per bytecode against the
/// prior's 8 on the data-structure suite, so their compiles were priced at a tenth).
pub fn unplanned_ir(loops: &tier_policy::Loops, bytecodes: u64) -> usize {
    usize::try_from(bytecodes.saturating_mul(measured_ir_per_bytecode(loops, Lowers::Body)))
        .unwrap_or(usize::MAX)
}

/// `unplanned_ir`'s IR per bytecode, for compiles of `lowers`.
pub fn measured_ir_per_bytecode(loops: &tier_policy::Loops, lowers: Lowers) -> u64 {
    let [ir, seen] = COMPILED[lowers as usize]
        .each_ref()
        .map(|count| count.load(std::sync::atomic::Ordering::Relaxed));
    ((PRIOR_BYTECODES * loops.ir_per_bytecode + ir) / (PRIOR_BYTECODES + seen)).max(1)
}

