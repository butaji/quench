use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self};
use quench_emit::{FunctionBuilderContext};
use std::rc::Rc;
use crate::compiled::tier_policy::{Loops, Priors};

use crate::compiled::loop_model::*;
use crate::compiled::tier_model::pricing;
use quench_rows::cost::{ByteCost, Bytes, CostKind, DependencyClass, Ir, Runs, Unit, threshold};
use quench_rows::depth::Depth;
use quench_runtime::vm::tier_policy::{ASSUMED_LOOP_TRIP, TEST_PRIORS as PRIORS};

const LOOPS: Loops = Loops {
    warmup_taken: 64,
    ir_per_bytecode: 8,
    prior_runs: 100,
    max_compilations: 8,
};

/// The entries a region of `span` ops must run at `trips` iterations each (the threshold, `cost::threshold`).
fn region_runs(priors: &Priors, span: u64, trips: u64) -> Runs {
    let (table, prices) = pricing(priors);
    threshold(&table, &prices, Unit::region(span, Runs::measured(trips)), Depth::Zero, Depth::Stencil)
}

#[test]
fn a_region_pays_once_its_iterations_repay_the_threshold() {
    // Entries at the assumed trip, each 8 iterations: required = R* x 8 x 4 remaining-divisor jumps, at least 64.
    let entries = region_runs(&PRIORS, 10, ASSUMED_LOOP_TRIP).get();
    assert_eq!(required_taken(&PRIORS, &LOOPS, 10), (entries * ASSUMED_LOOP_TRIP * 4).max(64) as u32);
    assert!(keeps_entering(&PRIORS, 10, entries, entries * ASSUMED_LOOP_TRIP));
    assert!(!keeps_entering(&PRIORS, 10, entries - 1, (entries - 1) * ASSUMED_LOOP_TRIP));
}

#[test]
fn a_cheap_compile_asks_the_warm_up_alone() {
    let cheap = Priors {
        costs: PRIORS
            .costs
            .with_ir(CostKind::CompilePerOpStencil, Ir::ZERO)
            .with_bytes(ByteCost::BytesPerOpStencil, Bytes::measured(0)),
        ..PRIORS
    };
    assert_eq!(required_taken(&cheap, &LOOPS, 10), LOOPS.warmup_taken);
}

#[test]
fn a_loop_that_saves_nothing_is_never_compiled() {
    let interpreted = PRIORS.costs.ir(CostKind::InterpPerBytecode);
    let free = Priors {
        costs: PRIORS.costs.with_ir(CostKind::BasePerBytecode, interpreted),
        ..PRIORS
    };
    assert_eq!(required_taken(&free, &LOOPS, 10), u32::MAX);
}

#[test]
fn a_site_keeps_its_region_while_entries_reach_the_threshold_at_its_trip() {
    let tiers = quench_runtime::vm::tier_policy::STATIC_ROWS;
    let entries = region_runs(&tiers.priors, 10, ASSUMED_LOOP_TRIP).get();
    let iterations = entries * ASSUMED_LOOP_TRIP;
    assert_eq!(repaid_entries(tiers, 10, entries - 1, iterations - ASSUMED_LOOP_TRIP), None);
    assert_eq!(repaid_entries(tiers, 10, entries, iterations), Some(u64::MAX));
    assert_eq!(repaid_entries(tiers, 10, 0, iterations), None);
}

#[test]
fn a_run_of_iterations_repays_its_entry_once_its_saving_exceeds_it() {
    // At the seeds one iteration of a 10-op span saves 20 x 10 = 200 Ir, and RegionEntry is 560 Ir:
    // two trips save 400 < 560, three save 600 > 560.
    let tiers = quench_runtime::vm::tier_policy::STATIC_ROWS;
    assert!(trip_repays_entry(tiers, 10, 3));
    assert!(!trip_repays_entry(tiers, 10, 2));
}

#[test]
fn a_body_pays_its_compile_at_the_threshold_from_the_tier_below() {
    let (table, prices) = pricing(&PRIORS);
    let unit = Unit::body(100, DependencyClass::Callee);
    let expected = threshold(&table, &prices, unit, Depth::Zero, Depth::Full).scaled(4);
    assert_eq!(body_required_taken(&PRIORS, false, 100), expected);
}

/// A process read or mutable VM dependency in admission must fail compilation.
mod static_admission {
    use crate::compiled::admission::{CompiledUnit, Decision, EntryDemand, PaidEntry, UnitFacts, UnitKind, UnitRequest, specialize};

    #[test]
    fn placement_keeps_local_work_separate_from_caller_demand() {
        for caller in [false, true] {
            for local in [false, true] {
                let paid = PaidEntry::for_residual(caller, local);
                assert_eq!(paid.is_some(), caller || local);
                if let Some(paid) = paid {
                    assert_eq!(paid.amortizes_locally(), local);
                }
            }
        }
    }

    #[test]
    fn native_demand_skips_the_local_work_probe() {
        let entry = EntryDemand::of(true, || panic!("redundant work probe"));
        assert_eq!(entry, EntryDemand::NativeCaller);
        assert_eq!(EntryDemand::of(false, || true), EntryDemand::LocalWork);
        assert_eq!(EntryDemand::of(false, || false), EntryDemand::Short);
        let requested = UnitFacts { entry, ..EMPTY };
        assert!(matches!(plan(UnitKind::Base, requested), Decision::Declined));
        let covered = UnitFacts { covers: true, ..requested };
        assert!(matches!(plan(UnitKind::Base, covered), Decision::Compile(_)));
        let indexed = UnitFacts { indexes_typed: true, ..covered };
        assert!(matches!(plan(UnitKind::Base, indexed), Decision::Declined));
    }

    const EMPTY: UnitFacts = UnitFacts {
        covers: false,
        entry: EntryDemand::Short,
        indexes_typed: false,
        wasm_first_entry: false,
        wasm_program: false,
        root_ok: false,
        base_lane_allowed: false,
    };

    const fn plan(kind: UnitKind, facts: UnitFacts) -> Decision<CompiledUnit> {
        specialize(UnitRequest { kind, facts })
    }

    #[test]
    fn stencil_coverage_precedes_amortization() {
        const {
            let covered = UnitFacts { covers: true, ..EMPTY };
            let ready = UnitFacts { entry: EntryDemand::LocalWork, ..covered };
            let indexed = UnitFacts { indexes_typed: true, ..ready };
            assert!(matches!(plan(UnitKind::Base, EMPTY), Decision::Declined));
            assert!(matches!(plan(UnitKind::Base, covered), Decision::Short));
            assert!(matches!(plan(UnitKind::Base, ready), Decision::Compile(_)));
            assert!(matches!(plan(UnitKind::Base, indexed), Decision::Declined));
        }
    }

    #[test]
    fn module_requires_a_wasm_root_and_ahead_is_unconditional() {
        const {
            let wasm = UnitFacts { wasm_program: true, root_ok: true, ..EMPTY };
            assert!(matches!(plan(UnitKind::Ahead, EMPTY), Decision::Compile(_)));
            assert!(matches!(plan(UnitKind::WasmModule, EMPTY), Decision::Declined));
            assert!(matches!(plan(UnitKind::WasmModule, wasm), Decision::Compile(_)));
        }
    }
}

#[test]
fn interpreted_backedges_pay_for_the_first_region_before_a_native_run_exists() {
    use quench_runtime::vm::{engine_types::LoopMemo, memo_entry::Decided, tier_policy::STATIC_ROWS};
    for span in [4, 5, 10, 100] {
        let taken = admission_taken(STATIC_ROWS, span);
        assert_ne!(taken, u32::MAX);
        assert!(matches!(
            decide(STATIC_ROWS, LoopMemo::start(), span, LoopHistory::Backedges(taken)),
            Decided::Compile(_)
        ));
        assert!(matches!(
            decide(STATIC_ROWS, LoopMemo::start(), span, LoopHistory::Native { entries: 1, trip: 0 }),
            Decided::Settled(_)
        ));
    }
}
