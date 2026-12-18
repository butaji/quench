//! The tier decision rule for a loop region. A region's code is promoted from the interpreter to stencils once its
//! entries reach `cost::threshold` (ski rental, `cost::next_depth`), priced per entry: an entry runs the span's ops
//! `trips` times and pays `RegionEntry`. The prices are the process's (`tier_model::pricing`); the per-op costs are the
//! calibrated table. The span is the region's ops, so the thresholds depend on it.

use super::tier_model::pricing;
use super::tier_policy::{Priors, Tiers};
use crate::compiled::admission::{Tier, tier_runs};
use quench_rows::cost::{CostKind, DependencyClass, Runs, Unit, repays_entry, threshold};
use quench_rows::depth::Depth;
use quench_rows::depth_state::{BJit, CapFor, Capped};
use quench_runtime::vm::engine_types::{LoopMemo, LoopPending, LoopResidual};
use quench_runtime::vm::memo_entry::{Decided, Promotion};
use quench_runtime::vm::tier_machine::{CodeResidual, Codes, loop_id_at};
use quench_rows::FunctionId;
use quench_rows::residual::Certificate;

/// The default depth a loop region's code runs at: the stencil stage (b-jit).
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
    pub linked_call: bool,
}

impl Warmup {
    fn region(self, span: u64, trips: u64) -> Unit {
        let mut unit = Unit::region(span, Runs::measured(trips));
        unit.linked_call = self.linked_call;
        unit
    }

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

/// Price the same evidence that admitted the site at `cap`. At its first promotion the native
/// entry count is necessarily zero, regardless of the work the interpreter has done.
pub fn decide_at(
    tiers: &Tiers,
    memo: LoopMemo,
    span: u64,
    history: LoopHistory,
    cap: CapFor,
) -> Decided<LoopPending> {
    let (table, prices) = pricing(&tiers.priors);
    let (entries, unit) = match history {
        LoopHistory::Backedges(seen) => {
            let (entries, trip) = seen.ahead(&tiers.priors);
            (entries, seen.region(span, trip))
        }
        LoopHistory::Native { entries, trip } => (entries, Unit::region(span, Runs::measured(trip))),
    };
    memo.decide(&table, &prices, unit, Runs::measured(entries), cap)
}

/// Price the same evidence at b-jit stencil cap.
pub fn decide(tiers: &Tiers, memo: LoopMemo, span: u64, history: LoopHistory) -> Decided<LoopPending> {
    decide_at(tiers, memo, span, history, CapFor::BJit(Capped::new()))
}

/// Installs a loop region's code at the depth `promotion` decided under `cap` (`Promotion::install_stencil` or
/// `Promotion::install_full`). The code memo holds it under `(Loop(function, header), depth)`, and its exit
/// `certificate` is counted in the Jones census by the code.
pub fn install_at(
    codes: &mut Codes,
    promotion: Promotion,
    function: FunctionId,
    header: u32,
    code: LoopResidual,
    certificate: Certificate,
    cap: CapFor,
) -> Result<(LoopMemo, std::rc::Rc<CodeResidual>), Promotion> {
    let (depth, memo) = install_promotion(promotion, cap, &code)?;
    code.count_exits(certificate);
    let key = loop_id_at(function, header, depth);
    let resident = codes.insert(function, key, depth, CodeResidual::Loop(code), certificate);
    Ok((memo, resident))
}

fn install_promotion(
    promotion: Promotion,
    cap: CapFor,
    code: &LoopResidual,
) -> Result<(Depth, LoopMemo), Promotion> {
    let result = if promotion.full_from().is_some() {
        match cap {
            CapFor::UJit(cap) => promotion.install_full(cap).map(|memo| (Depth::Full, memo)),
            CapFor::Compile(cap) => promotion.install_full(cap).map(|memo| (Depth::Full, memo)),
            CapFor::NoJit(_) | CapFor::BJit(_) => Err(promotion),
        }
    } else {
        promotion
            .install_stencil(Capped::<BJit>::new())
            .map(|memo| (REGION_DEPTH, memo))
    };
    result.inspect_err(|_| code.retire())
}

/// Installs a loop region's code as a stencil (`install_at` under `CapFor::BJit`).
pub fn install(
    codes: &mut Codes,
    promotion: Promotion,
    function: FunctionId,
    header: u32,
    code: LoopResidual,
    certificate: Certificate,
) -> Result<(LoopMemo, std::rc::Rc<CodeResidual>), Promotion> {
    install_at(codes, promotion, function, header, code, certificate, CapFor::BJit(Capped::new()))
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
    let (table, prices) = pricing(priors);
    if Runs::measured(entries) >= threshold(&table, &prices, seen.region(span, trip), Depth::Zero, REGION_DEPTH) {
        return Admission::Admit;
    }
    let unit = seen.region(span, seen.mean_trip());
    if seen.runs > 1 && !repays_entry(&priors.costs, unit, Depth::Zero, REGION_DEPTH) {
        return Admission::Never;
    }
    Admission::Wait(seen.taken.saturating_mul(2))
}

/// A lean stencil builds a lane activation on every run (`run_fresh`), and a general region runs
/// entry checks, parked dispatch rewarming, capture binding, and lane bookkeeping (exceeding
/// `BodyEntry`). Only bare regions enter the registers directly (`RegionEntry`).
pub fn crossing_cost(crossing: quench_runtime::vm::engine_types::Crossing) -> CostKind {
    use quench_runtime::vm::engine_types::Crossing;
    match crossing {
        Crossing::Lean | Crossing::General => CostKind::BodyEntry,
        Crossing::Bare => CostKind::RegionEntry,
    }
}

/// The savings must cover the published entry and the field probes left on each trip.
pub fn trip_repays_entry(tiers: &Tiers, unit: Unit, probes: u64) -> bool {
    quench_rows::cost::repays_with_probes(
        &tiers.priors.costs, unit, Depth::Zero, REGION_DEPTH, unit.trips.scaled(probes),
    )
}

/// The window savings must cover the published entries, residual probes, and early exits (`ExitReplay`) at `to`.
pub fn window_repays_entry_at(
    tiers: &Tiers,
    unit: Unit,
    probes: u64,
    window: (Runs, Runs),
    early_exits: Runs,
    to: Depth,
) -> bool {
    quench_rows::cost::repays_window(
        &tiers.priors.costs,
        unit,
        Depth::Zero,
        to,
        window,
        probes,
        early_exits,
    )
}

/// The window savings at stencil depth (`window_repays_entry_at(..., Depth::Stencil)`).
pub fn window_repays_entry(
    tiers: &Tiers,
    unit: Unit,
    probes: u64,
    window: (Runs, Runs),
    early_exits: Runs,
) -> bool {
    window_repays_entry_at(tiers, unit, probes, window, early_exits, REGION_DEPTH)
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
