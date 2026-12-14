use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::tier_policy::{Loops, Priors};

use crate::compiled::loop_model::*;
use crate::compiled::tier_model::pricing;
use quench_rows::cost::{CostKind, threshold};
use quench_rows::depth::Depth;
use quench_runtime::vm::tier_policy::TEST_PRIORS as PRIORS;

const LOOPS: Loops = Loops {
    warmup_taken: 64,
    ir_per_bytecode: 8,
    prior_runs: 100,
    max_compilations: 8,
};

/// The region's threshold at the priced table of `priors` (the machine's compile share, the process's prices).
fn region_runs(priors: &Priors) -> u64 {
    let (table, prices) = pricing(priors);
    threshold(&table, &prices, Depth::Zero, Depth::Stencil)
}

#[test]
fn a_region_pays_once_its_iterations_repay_the_threshold() {
    // Each backward jump is `remaining_divisor` runs' worth of future uses: the threshold times 4 jumps.
    let runs = region_runs(&PRIORS);
    assert_eq!(required_taken(&PRIORS, &LOOPS), (runs * 4).max(64) as u32);
    assert!(keeps_entering(&PRIORS, runs, 0));
    assert!(!keeps_entering(&PRIORS, runs - 1, 0));
}

#[test]
fn a_cheap_compile_asks_the_warm_up_alone() {
    let cheap = Priors {
        costs: PRIORS
            .costs
            .with(CostKind::CompilePerOpStencil, 0)
            .with(CostKind::BytesPerOpStencil, 0),
        ..PRIORS
    };
    assert_eq!(required_taken(&cheap, &LOOPS), LOOPS.warmup_taken);
}

#[test]
fn a_loop_that_saves_nothing_is_never_compiled() {
    let interpreted = PRIORS.costs.get(CostKind::InterpPerBytecode);
    let free = Priors {
        costs: PRIORS.costs.with(CostKind::BasePerBytecode, interpreted),
        ..PRIORS
    };
    assert_eq!(required_taken(&free, &LOOPS), u32::MAX);
}

#[test]
fn a_site_keeps_its_region_while_entries_and_iterations_reach_the_threshold() {
    let tiers = quench_runtime::vm::tier_policy::STATIC_ROWS;
    let runs = region_runs(&tiers.priors);
    assert_eq!(repaid_entries(tiers, 10, 0, runs - 1), None);
    assert_eq!(repaid_entries(tiers, 10, 1, runs - 1), Some(u64::MAX));
    assert_eq!(repaid_entries(tiers, 10, 0, runs), Some(u64::MAX));
}

#[test]
fn a_run_of_iterations_pays_its_entry_at_the_threshold() {
    let tiers = quench_runtime::vm::tier_policy::STATIC_ROWS;
    let runs = region_runs(&tiers.priors);
    assert!(trip_repays_entry(tiers, 10, runs));
    assert!(!trip_repays_entry(tiers, 10, runs - 1));
}

#[test]
fn a_body_pays_its_compile_at_the_threshold_from_the_tier_below() {
    let (table, prices) = pricing(&PRIORS);
    let expected = threshold(&table, &prices, Depth::Zero, Depth::Full) * 4;
    assert_eq!(body_required_taken(&PRIORS, false), expected);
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
