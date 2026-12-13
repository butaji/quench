//! The tier decision rule for a loop region (`tier-decision-rule-v1`, as `tier_model` has it for
//! a lane body): the compile is admitted where its net gain in nanoseconds is positive under
//! the credible lower bound of the iterations to come, and the site stops entering native code
//! where its entries cost more than the iterations they ran save.
//!
//! One iteration of a loop `span` bytecodes long saves `span x interpreter_ns x (1 - body_share)`
//! (`saved_per_iteration`); one entry costs `region_entry_ns`. The compile costs the learned
//! nanoseconds per IR instruction (`tier_model`) over the `ir_per_bytecode` of the span, at the
//! wall share of its time. The iterations to come are `taken / remaining_divisor` (Lindy).

use super::tier_model::{compile_wall_permille, interpreted_ns};
use super::tier_policy::{Loops, PER_MILLE, Priors, Tiers};

/// What one iteration of a loop `span` bytecodes long saves, in ns, over the interpreter.
#[quench_macros::test_visible]
fn saved_per_iteration(priors: &Priors, span: u64) -> u64 {
    interpreted_ns(priors.interpreter_ns, span, priors.body_share)
}

/// What the compile of a loop `span` bytecodes long costs the running program, plus the one
/// entry the compiled loop is entered by, in ns.
fn outlay_ns(
    priors: &Priors,
    loops: &Loops,
    span: u64,
    compile_ns_per_ir: u64,
    wall_permille: u64,
) -> u64 {
    priors.region_entry_ns
        + span * loops.ir_per_bytecode * compile_ns_per_ir * wall_permille / PER_MILLE
}

/// The fewest backward jumps after which `net_ns` is positive, and never fewer than the
/// warm-up: its call sites have linked and its entry facts are observed.
#[quench_macros::test_visible]
fn required_taken(
    priors: &Priors,
    loops: &Loops,
    span: u64,
    compile_ns_per_ir: u64,
    wall_permille: u64,
) -> u32 {
    let outlay = outlay_ns(priors, loops, span, compile_ns_per_ir, wall_permille);
    let future = outlay
        .checked_div(saved_per_iteration(priors, span))
        .map_or(u64::MAX, |paid| paid + 1);
    let taken = future.saturating_mul(priors.remaining_divisor);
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
        tiers.priors.compile_ns_per_ir,
        compile_wall_permille(&tiers.priors),
    )
}

/// What `iterations` over `entries` of the loop's native code (runs and declined entries) save
/// beyond the entries' region entries, in ns, the prior's `prior_runs` entries credited as having
/// repaid themselves. Negative where the entries cost more than the iterations save.
#[quench_macros::test_visible]
fn spare_ns(priors: &Priors, loops: &Loops, span: u64, entries: u64, iterations: u64) -> i128 {
    let entry_ns = i128::from(entry_ns(priors));
    let credit = i128::from(loops.prior_runs) * entry_ns;
    i128::from(iterations) * i128::from(saved_per_iteration(priors, span)) + credit
        - i128::from(entries) * entry_ns
}

/// The further entries the loop's native code repays after `entries` and `iterations`, each
/// costing one region entry from the spare (`spare_ns`), or `None` where the entries already cost
/// more. Iterations only add, so until the entries pass this count the site keeps entering.
pub fn repaid_entries(
    tiers: &Tiers,
    span: u64,
    entries: u64,
    iterations: u64,
) -> Option<u64> {
    let spare = u64::try_from(spare_ns(
        &tiers.priors,
        &tiers.loops,
        span,
        entries,
        iterations,
    ))
    .ok()?;
    Some(
        spare
            .checked_div(entry_ns(&tiers.priors))
            .unwrap_or(u64::MAX),
    )
}

/// What entering a loop region and leaving it costs, in ns: the prior's `region_entry_ns`. A tier decision is a
/// function of the program and the priors alone, so every run of a program decides the same.
pub fn entry_ns(priors: &Priors) -> u64 {
    priors.region_entry_ns
}

/// Whether a loop `span` bytecodes long whose runs take `trip` iterations each repays a region's entry within one run:
/// its b-jit saving per iteration (`base_saved_per_iteration`) over them, against the measured entry (`entry_ns`).
pub fn trip_repays_entry(tiers: &Tiers, span: u64, trip: u64) -> bool {
    trip.saturating_mul(base_saved_per_iteration(&tiers.priors, span)) >= entry_ns(&tiers.priors)
}

/// The iterations after which a loop body whose iterations work through `work` bytecodes pays
/// its `outlay` (`Vm::start_lane_method`): its plan, still to make where `unplanned`, takes the
/// program's own time. The iterations to come are `taken / remaining_divisor` as for a region.
#[quench_macros::test_visible]
fn body_required_taken(priors: &Priors, saved: u64, outlay: u64) -> u64 {
    outlay
        .checked_div(saved)
        .map_or(u64::MAX, |paid| paid + 1)
        .saturating_mul(priors.remaining_divisor)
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
    let plan = if unplanned { priors.plan_ns_per_ir } else { 0 };
    // The compile charged whole, as `promotion_taken`'s, against what an iteration saves over the tier below: the
    // b-jit region where the default mode runs one, the interpreter otherwise (TOD-2194).
    let outlay = priors.region_entry_ns
        + super::tier_model::outlay_ns(ir, plan, priors.compile_ns_per_ir, PER_MILLE);
    let work = body_work(&tiers.loops, span, ir);
    let below = if crate::compiled::admission::tier_runs(&[crate::compiled::admission::Tier::Base])
    {
        base_saved_per_iteration(priors, work)
    } else {
        0
    };
    body_required_taken(
        priors,
        saved_per_iteration(priors, work).saturating_sub(below),
        outlay,
    )
}

/// What one iteration of a loop `span` bytecodes long saves, in ns, in stencil code (b-jit).
fn base_saved_per_iteration(priors: &Priors, span: u64) -> u64 {
    interpreted_ns(priors.interpreter_ns, span, priors.base_body_share)
}

/// Whether a loop `span` bytecodes long whose regions took `native` iterations compiles to a b-jit
/// region (stencils) rather than a u-jit one: under `--b-jit` always, under
/// `--u-jit`/`--q-jit` never. In the default mode the b-jit region is the loop's first tier, by
/// construction, so the default never costs more than b-jit: the loop takes u-jit only once its
/// native iterations reach the point where the u-jit compile is repaid over the stencil region
/// (`promotion_taken`), counted in compiled code, not guessed from the interpreter's jumps.
pub fn base_region(tiers: &Tiers, span: u64, native: u64) -> bool {
    let _ = (tiers, span, native);
    true
}

/// The fewest iterations in all after which a u-jit region of a loop `span` bytecodes long is
/// ahead of its b-jit region (`ultra_ahead_of_base`), or `None` where it never is.
pub fn promotion_taken(tiers: &Tiers, span: u64) -> Option<u64> {
    let priors = &tiers.priors;
    let gain = saved_per_iteration(priors, span)
        .checked_sub(base_saved_per_iteration(priors, span))
        .filter(|gain| *gain > 0)?;
    // The b-jit region already runs, so the u-jit compile is all extra work, charged whole whichever thread runs it
    // (TOD-2194: savings over the remaining runs against the whole compile), not at the second core's wall share.
    // Its IR is the region compiles' measured ratio over the span (`lane_facts::measured_ir_per_bytecode`).
    let outlay = span
        .saturating_mul(super::lane_facts::measured_ir_per_bytecode(
            &tiers.loops,
            super::lane_facts::Lowers::Region,
        ))
        .saturating_mul(priors.compile_ns_per_ir);
    Some((outlay / gain + 1).saturating_mul(priors.remaining_divisor))
}

