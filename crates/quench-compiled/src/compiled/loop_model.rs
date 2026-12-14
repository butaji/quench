//! The tier decision rule for a loop region. A region's code is promoted from the interpreter to stencils
//! once its runs reach `cost::threshold` (ski rental, `cost::next_depth`). A run is one op's execution: each
//! entry and each iteration runs the span's ops once, so the runs of a site are its entries and iterations.
//! The prices are the process's (`tier_model::pricing`); the per-op costs are the calibrated table.
//!
//! The rule is per op: the threshold does not depend on the span's length, so the span arguments below
//! are the callers' (`Vm`'s loop sites) and do not change the answer.

use super::tier_model::pricing;
use super::tier_policy::{Loops, Priors, Tiers};
use crate::compiled::admission::{Tier, tier_runs};
use quench_rows::cost::threshold;
use quench_rows::depth::Depth;

/// The depth a loop region's code runs at: the stencil stage (b-jit).
const REGION_DEPTH: Depth = Depth::Stencil;

/// The runs a region must take before its compile pays: the threshold from the interpreter to its depth.
fn region_threshold(priors: &Priors) -> u64 {
    let (table, prices) = pricing(priors);
    threshold(&table, &prices, Depth::Zero, REGION_DEPTH)
}

/// The fewest backward jumps after which the region's compile pays, and never fewer than the warm-up. A
/// backward jump is one iteration; a run is `remaining_divisor` iterations' worth of future uses (Lindy).
#[quench_macros::test_visible]
fn required_taken(priors: &Priors, loops: &Loops) -> u32 {
    let taken = region_threshold(priors).saturating_mul(priors.remaining_divisor);
    u32::try_from(taken)
        .unwrap_or(u32::MAX)
        .max(loops.warmup_taken)
}

/// The backward jumps a loop takes in the interpreter before its compile pays; under `tier-stress` the
/// warm-up alone.
pub fn admission_taken(tiers: &Tiers, _span: u64) -> u32 {
    if tiers.admits_all {
        return tiers.loops.warmup_taken;
    }
    required_taken(&tiers.priors, &tiers.loops)
}

/// Whether a site whose native entries number `entries` and whose iterations number `iterations` keeps
/// its region: its runs (entries and iterations alike) reach the region's threshold.
#[quench_macros::test_visible]
fn keeps_entering(priors: &Priors, entries: u64, iterations: u64) -> bool {
    entries.saturating_add(iterations) >= region_threshold(priors)
}

/// Whether a site keeps entering its region at `entries` and `iterations`. Every entry is a run, so a kept
/// site stays kept whatever entries follow: the entries it repays are unbounded (`u64::MAX`); a site not
/// yet kept is `None`.
pub fn repaid_entries(tiers: &Tiers, _span: u64, entries: u64, iterations: u64) -> Option<u64> {
    keeps_entering(&tiers.priors, entries, iterations).then_some(u64::MAX)
}

/// Whether a loop whose runs take `trip` iterations each repays a region's entry within one run: the
/// trip's runs reach the region's threshold.
pub fn trip_repays_entry(tiers: &Tiers, _span: u64, trip: u64) -> bool {
    trip >= region_threshold(&tiers.priors)
}

/// The iterations after which a loop body pays its compile over the tier below it: the b-jit region where
/// the default mode runs one, the interpreter otherwise (`Vm::start_lane_method`). Its runs are its
/// iterations, as a region's are.
#[quench_macros::test_visible]
fn body_required_taken(priors: &Priors, below_base: bool) -> u64 {
    let below = if below_base {
        Depth::Stencil
    } else {
        Depth::Zero
    };
    let (table, prices) = pricing(priors);
    threshold(&table, &prices, below, Depth::Full).saturating_mul(priors.remaining_divisor)
}

/// `body_required_taken` at the costs of `tiers`; under `tier-stress` none.
pub fn body_taken(tiers: &Tiers, _span: u64, _ir: usize, _unplanned: bool) -> u64 {
    if tiers.admits_all {
        return 0;
    }
    body_required_taken(&tiers.priors, tier_runs(&[Tier::Base]))
}
