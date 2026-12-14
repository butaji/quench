//! The one promotion decision: whether a unit's runs (`ProgramStore::runs`) have made it due to
//! move from one depth to another.
//!
//! Depth 0 is the interpreter and the lane; depth 1 is the stencils. A decision names the pair it
//! moves between, and every threshold comparison goes through `promotion_due`, which holds each
//! pair's prior constant. The JIT thread replaces the body with the ski-rental formula
//! (`R* = ((1+p)c_k + λm_k)/(e_d − e_k)`, its costs from the `CostTable`) and keeps the signature.

use super::{TIER0_BLOCKED_RUNS, WARMUP_RUNS};

/// Where a unit runs: the interpreter or the lane (depth 0), or the stencils (depth 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Depth {
    /// The interpreter's general path, depth 0.
    Interpreter,
    /// The lane, depth 0: a lane view of the unit runs there.
    Lane,
    /// The stencils, depth 1.
    Stencil,
}

/// Whether `unit` has made enough `runs` to move from depth `from` to depth `to`. One match over
/// the pairs the tiers decide; every other pair keeps the warm-up.
///
/// - `Interpreter -> Lane`: a lane view of a function, once its runs are due (`entry_lane_view`).
/// - `Interpreter -> Interpreter`: an unlowered function lowers (`ResidualProgram::tier0_due`).
/// - `Lane -> Lane`: a lane view derives from an unlowered record that a live frame blocked
///   from lowering (`ResidualProgram::tier0_blocked`).
pub(crate) fn promotion_due(runs: u32, _unit: u32, from: Depth, to: Depth) -> bool {
    let threshold = match (from, to) {
        (Depth::Lane, Depth::Lane) => u32::from(TIER0_BLOCKED_RUNS),
        _ => u32::from(WARMUP_RUNS),
    };
    runs >= threshold
}
