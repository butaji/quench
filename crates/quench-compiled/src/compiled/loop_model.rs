//! The tier decision rule for a loop region (`tier-decision-rule-v1`, as `tier_model` has it for
//! a lane body). Each OSR decision builds the costs of the loop's candidates and asks `cost::pick`
//! which runs the work cheapest: the interpreter, against the region's b-jit code (or, for a loop
//! body, its u-jit code over the tier below it).
//!
//! The costs come from the calibrated table alone (`Priors::interpreted_cost`, `Priors::compiled_cost`,
//! `quench_rows::cost::CALIBRATED`): the interpreter runs a span's bytecodes at `InterpPerBytecode`
//! each, the region's code at `BasePerBytecode`, and each entry into the region costs `RegionEntry`.
//! The compile costs `CompilePerIr` over the `ir_per_bytecode` of the span, at the wall share of its
//! time (`CompileWallShare`), and is paid once, with the entry that enters the compiled loop.
//! The iterations to come are `taken / remaining_divisor` (Lindy), where a compile is irreversible.

use super::tier_model::compile_wall_permille;
use super::tier_policy::{Loops, PER_MILLE, Priors, Tiers};
use crate::compiled::admission::Tier;
use quench_rows::cost::{CostKind, TierCost, pick};

/// The interpreter's and the region's costs of `work` bytecodes run `runs` times: the region pays
/// `entry` each run and `compile` once. The interpreter is listed first, so a tie stays interpreted.
fn region_costs(priors: &Priors, work: u64, runs: u64, entry: u64, compile: u64) -> [TierCost; 2] {
    [
        TierCost {
            runs,
            ..priors.interpreted_cost(work)
        },
        TierCost {
            entry,
            compile,
            runs,
            ..priors.compiled_cost(Tier::Base, work)
        },
    ]
}

/// The same candidates with the region listed first, so a tie keeps an entered region.
fn kept_costs(priors: &Priors, work: u64, runs: u64, entry: u64, compile: u64) -> [TierCost; 2] {
    let [interpreted, region] = region_costs(priors, work, runs, entry, compile);
    [region, interpreted]
}

/// Whether the second of `costs` is the cheapest (`cost::pick`): a tie goes to the first.
fn second_wins(costs: &[TierCost; 2]) -> bool {
    pick(costs) == costs[1].tier
}

/// Whether the first of `costs` is the cheapest (`cost::pick`): a tie goes to it.
fn first_wins(costs: &[TierCost; 2]) -> bool {
    pick(costs) == costs[0].tier
}

/// The smallest `x` in `lo..=hi` where `holds`, which once true stays true; `hi` where none does.
fn first_admitted(mut lo: u64, mut hi: u64, holds: impl Fn(u64) -> bool) -> u64 {
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if holds(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

/// What compiling a loop `span` bytecodes long costs the running program, plus the one entry the
/// compiled loop is entered by, in Ir: `ir_per_bytecode` IR instructions a bytecode, at `CompilePerIr`
/// and the compile's wall share.
fn span_outlay_ir(priors: &Priors, loops: &Loops, span: u64, wall_permille: u64) -> u64 {
    priors.costs.get(CostKind::RegionEntry)
        + span * loops.ir_per_bytecode * priors.costs.get(CostKind::CompilePerIr) * wall_permille
            / PER_MILLE
}

/// The fewest backward jumps after which the region's compile pays, and never fewer than the
/// warm-up: its call sites have linked and its entry facts are observed.
#[quench_macros::test_visible]
fn required_taken(priors: &Priors, loops: &Loops, span: u64, wall_permille: u64) -> u32 {
    let outlay = span_outlay_ir(priors, loops, span, wall_permille);
    let pays = |taken: u64| {
        let runs = taken / priors.remaining_divisor;
        second_wins(&region_costs(priors, span, runs, 0, outlay))
    };
    let taken = first_admitted(0, u64::from(u32::MAX), pays);
    u32::try_from(taken)
        .unwrap_or(u32::MAX)
        .max(loops.warmup_taken)
}

/// The backward jumps a loop `span` bytecodes long takes in the interpreter before its compile
/// pays, at the compile cost of the priors; under `tier-stress` the warm-up alone.
pub fn admission_taken(tiers: &Tiers, span: u64) -> u32 {
    if tiers.admits_all {
        return tiers.loops.warmup_taken;
    }
    required_taken(
        &tiers.priors,
        &tiers.loops,
        span,
        compile_wall_permille(&tiers.priors),
    )
}

/// Whether a site whose native entries number `entries` and whose iterations number `iterations`
/// keeps entering its region: the entries cost no more than the iterations they ran save, the
/// prior's `prior_runs` entries credited as repaid.
#[quench_macros::test_visible]
fn keeps_entering(
    priors: &Priors,
    loops: &Loops,
    span: u64,
    entries: u64,
    iterations: u64,
) -> bool {
    let entry = entry_ir(priors);
    let credit = loops.prior_runs.saturating_mul(entry);
    let entered = entries.saturating_mul(entry).saturating_sub(credit);
    first_wins(&kept_costs(
        priors,
        iterations.saturating_mul(span),
        1,
        0,
        entered,
    ))
}

/// The further entries the loop's native code repays after `entries` and `iterations`, or `None`
/// where the entries already cost more. Iterations only add, so until the entries pass this count
/// the site keeps entering.
pub fn repaid_entries(tiers: &Tiers, span: u64, entries: u64, iterations: u64) -> Option<u64> {
    let keeps = |more: u64| {
        keeps_entering(
            &tiers.priors,
            &tiers.loops,
            span,
            entries.saturating_add(more),
            iterations,
        )
    };
    keeps(0).then(|| first_admitted(1, u64::from(u32::MAX), |more| !keeps(more)) - 1)
}

/// What entering a loop region and leaving it costs, in Ir: the table's `RegionEntry`. A tier decision is a
/// function of the program and the table alone, so every run of a program decides the same.
pub fn entry_ir(priors: &Priors) -> u64 {
    priors.costs.get(CostKind::RegionEntry)
}

/// Whether a loop `span` bytecodes long whose runs take `trip` iterations each repays a region's entry within one
/// run: the run's interpreted cost against the region's entry and its run.
pub fn trip_repays_entry(tiers: &Tiers, span: u64, trip: u64) -> bool {
    let priors = &tiers.priors;
    first_wins(&kept_costs(
        priors,
        trip.saturating_mul(span),
        1,
        entry_ir(priors),
        0,
    ))
}

/// The iterations after which a loop body whose iterations work through `work` bytecodes pays its
/// `outlay` over the tier below it, `below_base` where that tier is the b-jit region and the
/// interpreter otherwise (`Vm::start_lane_method`). The iterations to come are `taken / remaining_divisor`.
#[quench_macros::test_visible]
fn body_required_taken(priors: &Priors, work: u64, outlay: u64, below_base: bool) -> u64 {
    let below = if below_base {
        priors.compiled_cost(Tier::Base, work)
    } else {
        priors.interpreted_cost(work)
    };
    // The body's entries are not charged per iteration: its outlay is charged whole, as a region's is.
    let ahead = TierCost {
        entry: 0,
        compile: outlay,
        ..priors.compiled_cost(Tier::Ahead, work)
    };
    let pays = |taken: u64| {
        let runs = taken / priors.remaining_divisor;
        second_wins(&[TierCost { runs, ..below }, TierCost { runs, ..ahead }])
    };
    first_admitted(0, u64::from(u32::MAX), pays)
}

/// The bytecodes one iteration of a loop body of `ir` instructions works through: the body
/// inlines the loop's calls, so an iteration does the work of its instructions
/// (`ir_per_bytecode` each), and of the loop's span at least.
#[quench_macros::test_visible]
fn body_work(loops: &Loops, span: u64, ir: usize) -> u64 {
    span.max(
        ir as u64
            / super::lane_facts::measured_ir_per_bytecode(loops, super::lane_facts::Lowers::Body),
    )
}

/// `body_required_taken` at the costs of `tiers`; under `tier-stress` none.
pub fn body_taken(tiers: &Tiers, span: u64, ir: usize, unplanned: bool) -> u64 {
    if tiers.admits_all {
        return 0;
    }
    let priors = &tiers.priors;
    let plan = if unplanned {
        priors.costs.get(CostKind::PlanPerIr)
    } else {
        0
    };
    // The compile charged whole against what an iteration saves over the tier below: the b-jit
    // region where the default mode runs one, the interpreter otherwise (TOD-2194).
    let outlay = priors.costs.get(CostKind::RegionEntry)
        + super::tier_model::outlay_ir(
            ir,
            plan,
            priors.costs.get(CostKind::CompilePerIr),
            PER_MILLE,
        );
    let below = crate::compiled::admission::tier_runs(&[Tier::Base]);
    body_required_taken(
        priors,
        body_work(&tiers.loops, span, ir),
        outlay,
        below,
    )
}
