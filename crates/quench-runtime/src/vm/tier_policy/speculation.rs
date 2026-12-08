//! The cost model of a speculated fact: what a guard saves and what its exit costs, per site.

/// What a speculated fact costs and saves, in nanoseconds, from which a site's break-even rate
/// derives (`site_posterior::break_even`) with the posterior's quantile (`tier-decision-rule-v1`
/// section 4). Per execution a speculating read pays `guard_read_ns` when the fact holds and
/// `guard_exit_ns` (the leave, the interpreter's replay and the re-entry) when it does not; the
/// in-place generic read (`field_probe`) pays `probe_read_ns` either way. Speculation wins when
/// `p (probe - guard) > (1 - p) (exit - probe)`, so the break-even rate is
/// `(exit - probe) / (exit - guard)`.
pub struct Speculation {
    pub guard_read_ns: u32,
    pub probe_read_ns: u32,
    pub guard_exit_ns: u32,
    /// The standard-normal deviate of the posterior's lower 5% quantile: the Beta's quantile is
    /// taken as mean minus this many standard deviations (conservative for a skewed Beta).
    pub lower_quantile_z: f64,
}

/// A guarded read is a load and a compare; the probe is the VM cache's hit path; an exit costs
/// the region entry and exit plumbing (`Priors::region_entry_ns`, 140 ns) and the replayed
/// instructions of the leave.
pub const SPECULATION: Speculation = Speculation {
    guard_read_ns: 1,
    probe_read_ns: 6,
    guard_exit_ns: 200,
    lower_quantile_z: 1.645,
};
