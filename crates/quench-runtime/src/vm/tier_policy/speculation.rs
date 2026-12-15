//! The cost model of a speculated fact: what a guard saves and what its exit costs, per site.

use quench_rows::cost::{CALIBRATED, CostKind, Ir};

/// What a speculated fact costs and saves, in Ir, from which a site's break-even rate derives
/// (`SiteEvidence::speculates`, a `quench_rows` admission) with the posterior's quantile (`tier-decision-rule-v1` section 4).
/// Per execution a speculating read pays `guard_read_ir` when the fact holds and `guard_exit_ir`
/// (the leave, the interpreter's replay and the re-entry) when it does not; the in-place generic
/// read (`field_probe`) pays `probe_read_ir` either way. Speculation wins when
/// `p (probe - guard) > (1 - p) (exit - probe)`, so the break-even rate is
/// `(exit - probe) / (exit - guard)`.
pub struct Speculation {
    pub guard_read_ir: Ir,
    pub probe_read_ir: Ir,
    pub guard_exit_ir: Ir,
    /// The standard-normal deviate of the posterior's lower 5% quantile: the Beta's quantile is
    /// taken as mean minus this many standard deviations (conservative for a skewed Beta).
    pub lower_quantile_z: f64,
}

/// The costs come from the calibrated table. An exit is the region entry and exit plumbing
/// (`RegionEntry`) plus the replayed instructions of the leave (`ExitReplay`).
pub const SPECULATION: Speculation = Speculation {
    guard_read_ir: CALIBRATED.ir(CostKind::GuardRead),
    probe_read_ir: CALIBRATED.ir(CostKind::ProbeRead),
    guard_exit_ir: CALIBRATED.ir(CostKind::RegionEntry).plus(CALIBRATED.ir(CostKind::ExitReplay)),
    lower_quantile_z: 1.645,
};
