//! The tier decision rule for a loop region. A region's code is promoted from the interpreter to stencils once its
//! entries reach `cost::threshold` (ski rental, `cost::next_depth`), priced per entry: an entry runs the span's ops
//! `trips` times and pays `RegionEntry`. The prices are the process's (`tier_model::pricing`); the per-op costs are the
//! calibrated table. The span is the region's ops, so the thresholds depend on it.

use super::tier_model::pricing;
use super::tier_policy::{Loops, Priors, Tiers};
use crate::compiled::admission::{Tier, tier_runs};
use quench_rows::cost::{DependencyClass, Runs, Unit, repays_entry, threshold};
use quench_rows::depth::Depth;
use quench_rows::depth_state::{BJit, CapFor, Capped};
use quench_runtime::vm::engine_types::{LoopMemo, LoopPending, LoopResidual};
use quench_runtime::vm::memo_entry::{Decided, Promotion};
use quench_runtime::vm::tier_machine::{CodeResidual, Codes, loop_id};
use quench_rows::FunctionId;
use quench_rows::residual::Certificate;
use quench_runtime::vm::tier_policy::ASSUMED_LOOP_TRIP;

/// The depth a loop region's code runs at: the stencil stage (b-jit).
const REGION_DEPTH: Depth = Depth::Stencil;

/// Before a native sample, the interpreter has counted backward jumps. Afterwards
/// the region knows both its entries and the iterations per run.
pub enum LoopHistory {
    Backedges(u32),
    Native { entries: u64, trip: u64 },
}

/// Backward jumps charged per prospective entry, shared by warm-up and promotion.
fn jumps_per_entry(priors: &Priors) -> u64 {
    ASSUMED_LOOP_TRIP.saturating_mul(priors.remaining_divisor)
}

/// Price the same evidence that admitted the site. At its first promotion the native
/// entry count is necessarily zero, regardless of the work the interpreter has done.
pub fn decide(tiers: &Tiers, memo: LoopMemo, span: u64, history: LoopHistory) -> Decided<LoopPending> {
    let (table, prices) = pricing(&tiers.priors);
    let (entries, trip) = match history {
        LoopHistory::Backedges(taken) => (
            u64::from(taken).checked_div(jumps_per_entry(&tiers.priors)).unwrap_or(u64::MAX),
            ASSUMED_LOOP_TRIP,
        ),
        LoopHistory::Native { entries, trip } => (entries, trip),
    };
    let unit = Unit::region(span, Runs::measured(trip));
    memo.decide(&table, &prices, unit, Runs::measured(entries), CapFor::BJit(Capped::new()))
}

/// Installs a loop region's code as the stencil its compile decided (`Promotion::install_stencil`). The code memo holds
/// it under the loop's id, resting on `function`, and its exit `certificate` is counted in the Jones census by the code
/// (`PublishedCode::count_exits`). Returns the memo and the memo's residual, which the loop's cell holds. A promotion
/// that does not take it retires the code and hands the promotion back, and the caller gives the compile up.
pub fn install(
    codes: &mut Codes,
    promotion: Promotion,
    function: FunctionId,
    header: u32,
    code: LoopResidual,
    certificate: Certificate,
) -> Result<(LoopMemo, std::rc::Rc<CodeResidual>), Promotion> {
    let memo = match promotion.install_stencil(Capped::<BJit>::new()) {
        Ok(memo) => memo,
        Err(promotion) => {
            code.retire();
            return Err(promotion);
        }
    };
    code.count_exits(certificate);
    let resident = codes.insert(function, loop_id(function, header), REGION_DEPTH, CodeResidual::Loop(code), certificate);
    Ok((memo, resident))
}

/// The entries a region of `span` ops, each running `trips` iterations, must run before its compile pays: the
/// threshold from the interpreter to its depth.
fn region_threshold(priors: &Priors, span: u64, trips: Runs) -> Runs {
    let (table, prices) = pricing(priors);
    threshold(&table, &prices, Unit::region(span, trips), Depth::Zero, REGION_DEPTH)
}

/// The fewest backward jumps after which the region's compile pays, and never fewer than the warm-up. The entries
/// are priced at `ASSUMED_LOOP_TRIP` iterations each, a backward jump is one iteration, and a run is
/// `remaining_divisor` entries' worth of future uses (Lindy).
#[quench_macros::test_visible]
fn required_taken(priors: &Priors, loops: &Loops, span: u64) -> u32 {
    region_threshold(priors, span, Runs::measured(ASSUMED_LOOP_TRIP))
        .scaled(jumps_per_entry(priors))
        .saturating_u32()
        .max(loops.warmup_taken)
}

/// The backward jumps a loop of `span` ops takes in the interpreter before its compile pays; under `tier-stress`
/// the warm-up alone.
pub fn admission_taken(tiers: &Tiers, span: u64) -> u32 {
    if tiers.admits_all {
        return tiers.loops.warmup_taken;
    }
    required_taken(&tiers.priors, &tiers.loops, span)
}

/// Whether a site whose native entries number `entries` and whose iterations number `iterations` keeps its region:
/// at its mean trip (`iterations / entries`), its entries reach the region's threshold.
#[quench_macros::test_visible]
fn keeps_entering(priors: &Priors, span: u64, entries: u64, iterations: u64) -> bool {
    let trips = Runs::measured(iterations.checked_div(entries).unwrap_or(0));
    Runs::measured(entries) >= region_threshold(priors, span, trips)
}

/// Whether a site keeps entering its region at `entries` and `iterations`. Every entry is a run, so a kept site stays
/// kept whatever entries follow: the entries it repays are unbounded (`u64::MAX`); a site not yet kept is `None`.
pub fn repaid_entries(tiers: &Tiers, span: u64, entries: u64, iterations: u64) -> Option<u64> {
    keeps_entering(&tiers.priors, span, entries, iterations).then_some(u64::MAX)
}

/// Whether one entry of a loop of `span` ops repays its `RegionEntry` when its runs take `trip` iterations each:
/// the Ir the trips save exceed the entry's cost.
pub fn trip_repays_entry(tiers: &Tiers, span: u64, trip: u64) -> bool {
    repays_entry(&tiers.priors.costs, Unit::region(span, Runs::measured(trip)), Depth::Zero, REGION_DEPTH)
}

/// The iterations after which a loop body of `ops` ops pays its compile over the tier below it: the b-jit region
/// where the default mode runs one, the interpreter otherwise (`Vm::start_lane_method`). Its runs are its
/// iterations, each entering the body once.
#[quench_macros::test_visible]
fn body_required_taken(priors: &Priors, below_base: bool, ops: u64) -> Runs {
    let below = if below_base {
        Depth::Stencil
    } else {
        Depth::Zero
    };
    let (table, prices) = pricing(priors);
    let unit = Unit::body(ops, DependencyClass::Callee);
    threshold(&table, &prices, unit, below, Depth::Full).scaled(priors.remaining_divisor)
}

/// `body_required_taken` for a loop body of `ir` IR instructions at the costs of `tiers`; under `tier-stress` none.
pub fn body_taken(tiers: &Tiers, ir: usize) -> Runs {
    if tiers.admits_all {
        return Runs::ZERO;
    }
    body_required_taken(
        &tiers.priors,
        tier_runs(&[Tier::Base]),
        u64::try_from(ir).unwrap_or(u64::MAX),
    )
}
