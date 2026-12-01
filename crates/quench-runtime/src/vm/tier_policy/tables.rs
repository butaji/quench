//! The threshold rows the tier controllers read: the floor, the measured defaults, and the admitting rows for tests.

use super::*;

/// Each threshold at the least value its controller accepts. Thresholds only price
/// compilation, so this row must compute what `MEASURED` computes.
pub(super) const FLOOR: Tiers = Tiers {
    loops: Loops {
        warmup_taken: 2,
        ..MEASURED.loops
    },
    lane_body: LaneBody {
        warmup_entries: 2,
        reoptimize_exits: 2,
        compile_poll_interval: 0,
        ..MEASURED.lane_body
    },
    js_function: JsFunction {
        promotion_looks: [(1, 1), (2, 2), (3, 3), (4, 4)],
    },
    wasm: Wasm {
        promotion_entries: 1,
        backedges_per_entry: 2,
        eager_module_bytecodes: usize::MAX,
    },
    stitch: MEASURED.stitch,
    priors: MEASURED.priors,
    stress: true,
    admits_all: true,
    regexp_native_runs: 1,
};

pub(super) const MEASURED: Tiers = Tiers {
    loops: Loops {
        warmup_taken: 64,
        ir_per_bytecode: 8,
        prior_runs: 128,
        widen_after_leaves: 4,
        max_compilations: 16,
    },
    lane_body: LaneBody {
        warmup_entries: 400,
        base_entries: 8,
        reoptimize_share: 1,
        retire_after_runs: 1000,
        retire_share: 10,
        reoptimize_exits: 64,
        max_recompiles: 1,
        max_compiles: 3,
        max_osr_compiles: 3,
        max_lifetimes: 8,
        max_callee_recompiles: 1,
        late_call_calls: 4096,
        max_inlined_instructions: 96,
        compile_poll_interval: 64,
    },
    js_function: JsFunction {
        promotion_looks: [(32, 31), (64, 59), (128, 113), (255, 219)],
    },
    wasm: Wasm {
        promotion_entries: 32,
        backedges_per_entry: 1024,
        eager_module_bytecodes: 4096,
    },
    stitch: Stitch {
        max_instructions: 24,
        max_total_instructions: 96,
        window_registers: 32,
        max_depth: 3,
    },
    priors: Priors {
        interpreter_ns: 10,
        body_share: 300,
        compile_ns_per_ir: 2000,
        compile_wall_permille: 100,
        region_entry_ns: 140,
        body_entry_ns: 330,
        base_body_share: 500,
        quick_body_share: 400,
        quick_compile_permille: 670,
        remaining_divisor: 4,
        plan_ns_per_ir: 1500,
    },
    stress: false,
    admits_all: false,
    regexp_native_runs: 2000,
};

/// The measured rows admitting every eligible compile: for tests of what compiled code does, on
/// fixtures too small to repay one (`force_admission`).
#[cfg(any(test, feature = "test-support"))]
pub(super) const ADMITTING: Tiers = Tiers {
    admits_all: true,
    ..MEASURED
};
