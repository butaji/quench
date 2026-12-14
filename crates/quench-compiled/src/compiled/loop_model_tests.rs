use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::tier_policy::{Loops, PER_MILLE, Priors, Tiers};

use crate::compiled::loop_model::*;
use quench_rows::cost::CostKind;
use quench_runtime::vm::tier_policy::TEST_PRIORS as PRIORS;

const LOOPS: Loops = Loops {
    warmup_taken: 64,
    ir_per_bytecode: 8,
    prior_runs: 100,
    widen_after_leaves: 4,
    max_compilations: 8,
};

fn required(span: u64, wall: u64) -> u32 {
    required_taken(&PRIORS, &LOOPS, span, wall)
}

fn repays_entries(
    priors: &Priors,
    loops: &Loops,
    span: u64,
    entries: u64,
    iterations: u64,
) -> bool {
    keeps_entering(priors, loops, span, entries, iterations)
}

#[test]
fn the_repaid_entries_are_exactly_the_entries_the_spare_covers() {
    let tiers = quench_runtime::vm::tier_policy::STATIC_ROWS;
    let (entries, iterations) = (1_000, 1_000_000);
    let spare =
        repaid_entries(tiers, 10, entries, iterations).expect("the iterations repay the entries");
    assert!(repays_entries(
        &tiers.priors,
        &tiers.loops,
        10,
        entries + spare,
        iterations
    ));
    assert!(!repays_entries(
        &tiers.priors,
        &tiers.loops,
        10,
        entries + spare + 1,
        iterations
    ));
    assert_eq!(repaid_entries(tiers, 10, 1_000_000_000, 0), None);
}

#[test]
fn a_longer_body_saves_more_per_iteration_and_compile_cost_grows_with_it_alike() {
    // Both sizes need 4,800 trips for the compile. The 560 Ir entry (140 ns) needs
    // three more trips at 200 Ir saved (50 ns), or one at 800 Ir saved.
    assert_eq!(required(10, PER_MILLE), 4_803 * PRIORS.remaining_divisor as u32);
    assert_eq!(required(40, PER_MILLE), 4_801 * PRIORS.remaining_divisor as u32);
}

#[test]
fn a_shared_core_asks_more_iterations_and_a_second_core_fewer() {
    assert!(required(10, 100) < required(10, PER_MILLE));
}

#[test]
fn a_cheap_compile_asks_the_warm_up_alone() {
    let cheap = Priors {
        costs: PRIORS.costs.with(CostKind::CompilePerIr, 1),
        ..PRIORS
    };
    assert_eq!(required_taken(&cheap, &LOOPS, 10, 100), LOOPS.warmup_taken);
}

#[test]
fn a_loop_that_saves_nothing_is_never_compiled() {
    let interpreted = PRIORS.costs.get(CostKind::InterpPerBytecode);
    let free = Priors {
        costs: PRIORS.costs.with(CostKind::BasePerBytecode, interpreted),
        ..PRIORS
    };
    assert_eq!(required_taken(&free, &LOOPS, 10, PER_MILLE), u32::MAX);
}

#[test]
fn a_body_that_inlines_its_calls_asks_iterations_for_its_own_size() {
    // 8,000 instructions planned (12 ms) and compiled (24 ms at full wall) work through 1,000
    // bytecodes an iteration, 7 ns saved each: some 20,000 iterations, though the span is 10.
    let outlay = crate::compiled::tier_model::outlay_ir(
        8_000,
        PRIORS.costs.get(CostKind::PlanPerIr),
        PRIORS.costs.get(CostKind::CompilePerIr),
        PER_MILLE,
    );
    let taken = body_required_taken(&PRIORS, body_work(&LOOPS, 10, 8_000), outlay, false);
    assert!(taken > 19_000 && taken < 22_000, "{taken}");
    assert_eq!(body_work(&LOOPS, 10, 40), 10);
}

#[test]
fn runs_of_many_iterations_repay_their_entries() {
    // 200 Ir (50 ns) per stencil iteration against a 560 Ir entry (140 ns). Only three trips repay it.
    assert!(!repays_entries(&PRIORS, &LOOPS, 10, 1_000_000, 2_000_000));
    assert!(repays_entries(&PRIORS, &LOOPS, 10, 1_000_000, 3_000_000));
    assert!(repays_entries(&PRIORS, &LOOPS, 10, 1_000_000, 5_000_000));
}

#[test]
fn runs_that_leave_before_their_backward_jump_exhaust_the_prior() {
    // The prior credits 100 entries; a site entered without iterations pays for the 101st.
    assert!(repays_entries(&PRIORS, &LOOPS, 10, 100, 0));
    assert!(!repays_entries(&PRIORS, &LOOPS, 10, 101, 0));
}

#[test]
fn declined_entries_count_as_runs_without_iterations() {
    // Richards' list walk: 6M entries at 0.02 iterations an entry.
    assert!(!repays_entries(&PRIORS, &LOOPS, 10, 6_000_000, 120_000));
}

#[test]
fn a_site_whose_runs_pay_keeps_entering_however_many_entries_it_makes() {
    assert!(repays_entries(
        &PRIORS,
        &LOOPS,
        10,
        u64::from(u32::MAX),
        u64::from(u32::MAX) * 3
    ));
}

#[test]
fn stencil_admission_and_retirement_ignore_other_backends() {
    let interpreted = PRIORS.costs.get(CostKind::InterpPerBytecode);
    let other = Priors {
        costs: PRIORS.costs.with(CostKind::AheadPerBytecode, interpreted),
        ..PRIORS
    };
    assert_eq!(required_taken(&other, &LOOPS, 10, PER_MILLE), required(10, PER_MILLE));
    assert_eq!(
        keeps_entering(&other, &LOOPS, 10, 500, 800),
        keeps_entering(&PRIORS, &LOOPS, 10, 500, 800)
    );
}

/// A process read or mutable VM dependency in admission must fail compilation.
mod static_admission {
    use crate::compiled::admission::{CompiledUnit, Decision, UnitFacts, UnitKind, UnitRequest, specialize};

    const EMPTY: UnitFacts = UnitFacts {
        covers: false,
        amortizes: false,
        called_by_bodies: false,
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
            let ready = UnitFacts { amortizes: true, ..covered };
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
