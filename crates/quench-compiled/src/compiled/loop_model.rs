//! The tier decision rule for a loop region. A region's code is promoted from the interpreter to stencils once its
//! entries reach `cost::threshold` (ski rental, `cost::next_depth`), priced per entry: an entry runs the span's ops
//! `trips` times and pays `RegionEntry`. The prices are the process's (`tier_model::pricing`); the per-op costs are the
//! calibrated table. The span is the region's ops, so the thresholds depend on it.

use super::tier_model::pricing;
use super::tier_policy::{Priors, Tiers};
use crate::compiled::admission::{Tier, tier_runs};
use quench_rows::cost::{DependencyClass, Runs, Unit, repays_entry, threshold};
use quench_rows::depth::Depth;
use quench_rows::depth_state::{BJit, CapFor, Capped};
use quench_runtime::vm::engine_types::{LoopMemo, LoopPending, LoopResidual};
use quench_runtime::vm::memo_entry::{Decided, Promotion};
use quench_runtime::vm::tier_machine::{CodeResidual, Codes, loop_id};
use quench_rows::FunctionId;
use quench_rows::residual::Certificate;

/// The depth a loop region's code runs at: the stencil stage (b-jit).
const REGION_DEPTH: Depth = Depth::Stencil;

/// Before a native sample, the interpreter's warm-up has counted the loop's backward jumps and runs
/// (`Warmup`). Afterwards the region knows both its entries and the iterations per run.
pub enum LoopHistory {
    Backedges(Warmup),
    Native { entries: u64, trip: u64 },
}

/// What a site's warm-up has seen in the interpreter: its backward jumps (`taken`) and the runs of the loop they came
/// in (`runs`, one per activation the jumps were taken in). A run's own trip is the measured mean, never a prior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Warmup {
    pub taken: u32,
    pub runs: u32,
}

impl Warmup {
    /// The entries and the iterations per entry still to come, by Lindy: a `remaining_divisor` share of the runs
    /// and of the iterations seen. The entry that would run the region now is one of them.
    fn ahead(self, priors: &Priors) -> (u64, u64) {
        let entries = u64::from(self.runs).div_ceil(priors.remaining_divisor).max(1);
        (entries, u64::from(self.taken) / priors.remaining_divisor / entries)
    }

    /// The iterations of one run, measured.
    fn mean_trip(self) -> u64 {
        u64::from(self.taken) / u64::from(self.runs.max(1))
    }
}

/// The model's word on a warming site (`admission`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// The compile pays now.
    Admit,
    /// Weigh it again at this many backward jumps.
    Wait(u32),
    /// The loop's runs are measured and their trip saves less than an entry costs: no compile ever pays.
    Never,
}

/// Price the same evidence that admitted the site. At its first promotion the native
/// entry count is necessarily zero, regardless of the work the interpreter has done.
pub fn decide(tiers: &Tiers, memo: LoopMemo, span: u64, history: LoopHistory) -> Decided<LoopPending> {
    let (table, prices) = pricing(&tiers.priors);
    let (entries, trip) = match history {
        LoopHistory::Backedges(seen) => seen.ahead(&tiers.priors),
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

/// The model's word on a site whose warm-up has seen `seen`: a compile pays where the entries still to come reach the
/// region's threshold at the trip still to come (`Warmup::ahead`); a loop whose runs are measured (more than one)
/// at a mean trip that repays no entry never pays; else the site weighs again once its backward jumps double, as a
/// running loop's trip grows with them. Under `tier-stress` every site is admitted after its warm-up.
pub fn admission(tiers: &Tiers, span: u64, seen: Warmup) -> Admission {
    if tiers.admits_all {
        return Admission::Admit;
    }
    weigh_warmup(&tiers.priors, span, seen)
}

/// `admission` at `priors`.
#[quench_macros::test_visible]
fn weigh_warmup(priors: &Priors, span: u64, seen: Warmup) -> Admission {
    let (entries, trip) = seen.ahead(priors);
    if Runs::measured(entries) >= region_threshold(priors, span, Runs::measured(trip)) {
        return Admission::Admit;
    }
    let unit = Unit::region(span, Runs::measured(seen.mean_trip()));
    if seen.runs > 1 && !repays_entry(&priors.costs, unit, Depth::Zero, REGION_DEPTH) {
        return Admission::Never;
    }
    Admission::Wait(seen.taken.saturating_mul(2))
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
