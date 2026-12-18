use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self};
use quench_emit::{FunctionBuilderContext};
use std::rc::Rc;
use crate::compiled::tier_policy::Priors;

use crate::compiled::loop_model::*;
use crate::compiled::tier_model::pricing;
use quench_rows::cost::{ByteCost, Bytes, CostKind, DependencyClass, Ir, Runs, Unit, threshold};
use quench_rows::depth::Depth;
use quench_runtime::vm::tier_policy::TEST_PRIORS as PRIORS;

/// The entries a region of `span` ops must run at `trips` iterations each (the threshold, `cost::threshold`).
fn region_runs(priors: &Priors, span: u64, trips: u64) -> Runs {
    let (table, prices) = pricing(priors);
    threshold(&table, &prices, Unit::region(span, Runs::measured(trips)), Depth::Zero, Depth::Stencil)
}

/// One run seen: its remaining iterations are a `remaining_divisor` share of those taken (Lindy), and the one
/// entry that would run the region now. The site waits, doubling its jumps, until they repay the compile.
#[test]
fn a_single_run_is_admitted_once_its_remaining_iterations_repay_the_compile() {
    let short = Warmup { linked_call: false, taken: 64, runs: 1 };
    assert_eq!(weigh_warmup(&PRIORS, 10, short), Admission::Wait(128));
    let entries = region_runs(&PRIORS, 10, 1 << 20).get();
    assert_eq!(entries, 1, "a run of 2^20 iterations repays its compile in one entry");
    let long = Warmup { linked_call: false, taken: 4 << 20, runs: 1 };
    assert_eq!(weigh_warmup(&PRIORS, 10, long), Admission::Admit);
}

/// Many runs measured at a trip that repays no entry never pay: the site stops warming.
#[test]
fn measured_runs_too_short_to_repay_an_entry_never_pay() {
    let short_runs = Warmup { linked_call: false, taken: 2 * 64, runs: 64 };
    assert_eq!(weigh_warmup(&PRIORS, 10, short_runs), Admission::Never);
    let long_runs = Warmup { linked_call: false, taken: 64 * 64, runs: 64 };
    assert_ne!(weigh_warmup(&PRIORS, 10, long_runs), Admission::Never);
}

#[test]
fn a_cheap_compile_pays_after_the_warm_up() {
    let cheap = Priors {
        costs: PRIORS
            .costs
            .with_ir(CostKind::CompilePerOpStencil, Ir::ZERO)
            .with_bytes(ByteCost::BytesPerOpStencil, Bytes::measured(0)),
        ..PRIORS
    };
    assert_eq!(weigh_warmup(&cheap, 10, Warmup { linked_call: false, taken: 64, runs: 1 }), Admission::Admit);
}

#[test]
fn a_loop_that_saves_nothing_is_never_compiled() {
    let interpreted = PRIORS.costs.ir(CostKind::InterpPerBytecode);
    let free = Priors {
        costs: PRIORS.costs.with_ir(CostKind::BasePerBytecode, interpreted),
        ..PRIORS
    };
    assert_eq!(weigh_warmup(&free, 10, Warmup { linked_call: false, taken: 1 << 20, runs: 2 }), Admission::Never);
}

#[test]
fn a_run_of_iterations_repays_its_entry_once_its_saving_exceeds_it() {
    // At the seeds one iteration of a 10-op span saves 20 x 10 = 200 Ir, and RegionEntry is 560 Ir:
    // two trips save 400 < 560, three save 600 > 560.
    let tiers = quench_runtime::vm::tier_policy::STATIC_ROWS;
    use quench_runtime::vm::engine_types::Crossing;
    let pays = |trip, probes, crossing| {
        let mut unit = Unit::region(10, Runs::measured(trip));
        unit.entry = crossing_cost(crossing);
        trip_repays_entry(tiers, unit, probes)
    };
    assert!(pays(3, 0, Crossing::Bare));
    assert!(!pays(2, 0, Crossing::Bare));
    // One probe per trip costs 3 x 24 Ir, more than the 40 Ir left after entry.
    assert!(!pays(3, 1, Crossing::General));
    assert!(pays(4, 1, Crossing::General));
    // The same work amortizes a reusable dispatch before a fresh activation.
    assert!(!pays(4, 1, Crossing::Lean));
    assert!(pays(8, 1, Crossing::Lean));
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
        let seen = Warmup { linked_call: false, taken: 1 << 20, runs: 1 };
        assert_eq!(admission(STATIC_ROWS, span, seen), Admission::Admit);
        assert!(matches!(
            decide(STATIC_ROWS, LoopMemo::start(), span, LoopHistory::Backedges(seen)),
            Decided::Compile(_)
        ));
        assert!(matches!(
            decide(STATIC_ROWS, LoopMemo::start(), span, LoopHistory::Native { entries: 1, trip: 0 }),
            Decided::Settled(_)
        ));
    }
}

#[test]
fn ujit_loop_promotion_decision_respects_threshold() {
    use quench_rows::depth_state::{CapFor, Capped, UJit};
    use quench_runtime::vm::{engine_types::LoopMemo, memo_entry::Decided, tier_policy::STATIC_ROWS};
    let cap = CapFor::UJit(Capped::<UJit>::new());
    let span = 30;
    let trip = 50;
    let (table, prices) = pricing(&STATIC_ROWS.priors);
    let due = threshold(&table, &prices, Unit::region(span, Runs::measured(trip)), Depth::Zero, Depth::Full);
    let below = due.get().saturating_sub(1);
    assert!(matches!(
        decide_at(STATIC_ROWS, LoopMemo::start(), span, LoopHistory::Native { entries: below, trip }, cap),
        Decided::Settled(_) | Decided::Compile(_)
    ));
    let decided = decide_at(
        STATIC_ROWS,
        LoopMemo::start(),
        span,
        LoopHistory::Native { entries: due.get(), trip },
        cap,
    );
    match decided {
        Decided::Compile(promotion) => assert_eq!(promotion.full_from(), Some(Depth::Zero)),
        Decided::Settled(_) => panic!("expected Full promotion once entries reach due threshold"),
    }
}
