//! The one promotion decision: whether a unit's runs (`ProgramStore::runs`) have made it due to
//! move from one depth to another.
//!
//! Depth 0 is the interpreter and the lane; depth 1 is the stencils. A decision names the pair it
//! moves between, and every threshold comparison goes through `promotion_due`, which holds each
//! pair's prior constant. The JIT thread replaces the body with the ski-rental formula
//! (`R* = ((1+p)c_k + λm_k)/(e_d − e_k)`, its costs from the `CostTable`) and keeps the signature.

use super::{HOT_LOOP_BACK_EDGES, TIER0_BLOCKED_RUNS, Tiers, WARMUP_RUNS};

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

/// What a count is of: a function's runs, or a loop region's back edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    /// A function: its entries.
    Function,
    /// A loop region: its back edges (`ProgramStore::loop_back_edge_due`).
    Loop,
}

/// Whether a unit of kind `unit` has made enough `runs` to move from depth `from` to depth `to`.
/// One match over the pairs the tiers decide; every other pair keeps the warm-up.
///
/// - `Function`, `Interpreter -> Lane`: a lane view of a function, once its runs are due
///   (`entry_lane_view`).
/// - `Loop`, `Interpreter -> Lane`: a loop's view-less back edges, which derive its function's
///   view (`Vm::note_back_edge`); the work it spans is the separate budget `LANE_VIEW_LOOP_PAYBACK`.
/// - `Function`, `Interpreter -> Interpreter`: an unlowered function lowers
///   (`ResidualProgram::tier0_due`).
/// - `Function`, `Lane -> Lane`: a lane view derives from an unlowered record that a live frame
///   blocked from lowering (`ResidualProgram::tier0_blocked`).
/// - `Function`, `Interpreter -> Stencil`: a Wasm function's root compile, at the module's
///   `wasm.promotion_entries`.
pub(crate) fn promotion_due(runs: u32, unit: Unit, from: Depth, to: Depth, tiers: &Tiers) -> bool {
    let threshold = match (unit, from, to) {
        (Unit::Loop, Depth::Interpreter, Depth::Lane) => u32::from(HOT_LOOP_BACK_EDGES),
        (_, Depth::Lane, Depth::Lane) => u32::from(TIER0_BLOCKED_RUNS),
        (_, Depth::Interpreter, Depth::Stencil) => u32::from(tiers.wasm.promotion_entries),
        _ => u32::from(WARMUP_RUNS),
    };
    runs >= threshold
}
