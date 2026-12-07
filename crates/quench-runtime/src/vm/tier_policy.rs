//! When code moves between tiers: every threshold the tier controllers read, in one table.
//!
//! The controllers (`LoopTier` and `LoopSite`, `LaneBody`, `JsTierState`, `WasmTierState`)
//! own their states and transitions; this module owns the numbers those transitions compare
//! against, and what each memory policy lets compile. A tuning experiment changes a row here,
//! never a controller.

use crate::jit_mode::Tier;

mod limits;
mod modes;
mod tables;
pub use limits::*;
use tables::*;

/// The stitch threshold divides the native runs a regexp has run: a thirty-second.
const REGEXP_STITCH_DIVISOR: u32 = 32;

/// The thresholds every tier controller reads.
#[quench_macros::test_visible]
pub struct Tiers {
    pub loops: Loops,
    pub lane_body: LaneBody,
    pub(crate) js_function: JsFunction,
    pub wasm: Wasm,
    pub stitch: Stitch,
    pub priors: Priors,
    /// Whether every eligible compile is admitted and every JavaScript compilation arm is on, so a
    /// run checks each tier against the interpreter (`Tiers::admits_all`).
    pub(crate) stress: bool,
    /// Whether the tier models admit every eligible compile, whatever it would repay.
    pub admits_all: bool,
    /// The searches a regexp program runs interpreted before it is compiled to native code
    /// (`regexp_native`): compiling costs about what this many searches of a small program do.
    pub regexp_native_runs: u32,
}

/// The priors the model tests pin their arithmetic to.

/// The runs a loop-free function makes unlowered before a later call lowers it
/// (`bytecode::tier0`): the runs a lane view waits for (`LANE_VIEW_DEFERRED_RUNS`), so the
/// lowering lands before its view derives. Octane-code-load instructions against lowering
/// at the first read: -9.8% at four, -8.2% at two; mobx-startup -0.5% at both.
pub(crate) const TIER0_RUNS: u8 = 4;

/// The calls past `TIER0_RUNS` whose lowering a live frame of the function blocked, after
/// which its lane view derives from the unlowered record (`ResidualProgram::tier0_blocked`).
pub(crate) const TIER0_BLOCKED_RUNS: u8 = 16;

/// Stitch-inlining: the callee rows the b-jit stitcher splices in place of a direct-cell call row
/// (`base_region::inline_plan`).
pub struct Stitch {
    /// The longest callee body, in bytecodes: the accessors and arithmetic helpers whose call
    /// costs more than their work.
    pub max_instructions: usize,
    /// The callee bytecodes one stitch inlines in all, so a hot loop's code stays a few call
    /// bodies' worth.
    pub max_total_instructions: usize,
    /// The frame slots above the caller's registers the inlined callees' windows may take: the room
    /// a body's recovery reserves past its activation (`LaneRecoverySpace`).
    pub window_registers: u32,
    /// The inline depth: activations a leave inside inlined code materializes, the caller's
    /// included.
    pub max_depth: usize,
}

/// The rounds a residual whole-program solve (`aot::residual::kinds`) runs past the last one that reached a new
/// function before its integer joins stop only at the constants the program compares with, not at every constant
/// (delayed widening with thresholds: Blanchet et al., "A static analyzer for large safety-critical software", PLDI
/// 2003). A counter that steps one constant a round otherwise takes a round per constant of the program, each solving
/// every function: navier-stokes' stock program took 141 rounds and 4.4 s. Two rounds already keep richards' fields
/// bounded into their literals; four leave a margin.
pub const RESIDUAL_THRESHOLD_ROUNDS: usize = 4;

/// The rounds past the last one that reached a new function before a residual solve's integer joins stop at no
/// constant, a bound doubling its bits a join (at most five steps to int32's end): a counter joined across many loops
/// otherwise climbs the program's compared constants one a round, and regexp.js compares with more than its 64-round
/// budget holds (`kinds::MOST_ROUNDS`). A comparison still narrows a counter where it is tested. Sixteen rounds keep
/// every ladder the other V8-v7 programs climb.
pub const RESIDUAL_WIDTH_ROUNDS: usize = 16;

/// The IR instructions past which a residual image's function compiles at `CompileLevel::Large` (one-pass register
/// allocation): the backtracking allocator's scratch grows with the body, and the bodies past this are straight-line
/// setup that runs once (earley-boyer's entry, its rule lists' thousands of pair literals: 76K instructions). No
/// V8-v7 image has another function past 3K.
pub const RESIDUAL_LARGE_BODY_INSTRUCTIONS: usize = 1 << 14;

/// The Ir-equivalent of one indirect-branch miss, in milli-Ir: the wall time a miss costs at the rate the core
/// retires Ir. Calibrated on x86_64 (4 cores, Linux 6.18, `taskset -c 2`, 2026-12-05) with p4_poly_dispatch, whose
/// four-class site rotates its receivers: 100 iterations of 500K calls took 42 ms with compares (21.5 Ir a call,
/// 25.6 Ir/ns) and 72 ms through the table (20.5 Ir a call, one callgrind indirect miss a call), so a miss costs
/// 0.6 ns, 15.4 Ir.
pub const INDIRECT_MISS_MILLI_IR: u64 = 15_400;

/// How a residual method call on a union of classes reaches its method (`aot::residual::union_emit::dispatch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidualDispatch {
    /// The class word compared with each class but the last, one direct call per arm.
    Compares,
    /// One load from a table of the methods by the class word and one indirect call.
    Table,
}

impl ResidualDispatch {
    /// The expected cost of one call through this dispatch on a union of `classes` classes calling `functions`
    /// distinct methods, in milli-Ir, receivers spread evenly. A compare and its branch are 2 Ir, and the arm of the
    /// i-th class (from 0) is reached after `min(i + 1, classes - 1)` of them; a history predictor learns the chain
    /// (p4's compares miss 89 times in 2M calls). The table is its address and entry loads, 2 Ir, plus an indirect
    /// miss (`INDIRECT_MISS_MILLI_IR`) each time the target changes, `(functions - 1) / functions` of the calls.
    pub fn cost(self, classes: u64, functions: u64) -> u64 {
        match self {
            Self::Compares => {
                let reached: u64 = (0..classes)
                    .map(|i| (i + 1).min(classes.saturating_sub(1)))
                    .sum();
                2_000 * reached / classes.max(1)
            }
            Self::Table => {
                2_000 + INDIRECT_MISS_MILLI_IR * functions.saturating_sub(1) / functions.max(1)
            }
        }
    }

    /// The cheaper dispatch for a union of `classes` classes calling `functions` distinct methods (pick = argmin cost):
    /// compares while the chain costs less than the table's misses, which on the calibrated miss is up to 15 classes.
    pub fn pick(classes: u64, functions: u64) -> Self {
        [Self::Compares, Self::Table]
            .into_iter()
            .min_by_key(|dispatch| dispatch.cost(classes, functions))
            .unwrap_or(Self::Compares)
    }
}

/// Parts per thousand, the unit of a prior's share.
pub const PER_MILLE: u64 = 1000;

/// The priors the tier model starts from, each a statement about the world until the engine's own
/// measurements replace it (`tier-decision-rule-v1`): nothing here is fitted to a benchmark row.
pub struct Priors {
    /// Nanoseconds an interpreted lane bytecode takes.
    pub interpreter_ns: u64,
    /// A u-jit body's per-bytecode time as a share of the interpreter's, in thousandths: bodies
    /// run 2 to 5 times faster per entry than the interpreter once entered (inclusive timing).
    pub body_share: u64,
    /// Nanoseconds the code generator takes to compile one IR instruction: a fixed price on the
    /// compile's work (the running ratio it replaced settled at 1.3-2.2 us on JS3 rows).
    pub compile_ns_per_ir: u64,
    /// The part per thousand of a compile's time that waits on the running program: compiles run
    /// on the code generator's thread, so most of their time overlaps it (two cores).
    pub compile_wall_permille: u64,
    /// Nanoseconds entering a loop region from the lane costs per call, and a body's entry
    /// (measured about 300 ns: some 1,100 instructions at 0.3 ns).
    pub region_entry_ns: u64,
    pub body_entry_ns: u64,
    /// A b-jit body's per-bytecode time as a share of the interpreter's: stencil code runs about
    /// half of it (values stay in the frame). Its entry is `body_entry_ns`, as a u-jit body's: both
    /// publish a `LaneMethod` the one entry driver runs (`lane_body_entry`, `Vm::run_lane_body`),
    /// whose binding of the lane frame is the crossing's cost, not the code the body enters.
    pub base_body_share: u64,
    /// A u-jit body compiled without the mid-end (`CompileLevel::Quick`: no e-graph, no loop
    /// unswitching), as a share of the interpreter's time per bytecode, and the share of an
    /// optimized compile's time its compile takes, both per mille. Richards' compile profile
    /// (Nov 18): of 972M Ir of Cranelift, the e-graph took 179M and poll unswitching 140M, so a
    /// quick compile costs about two thirds; its code keeps the values the e-graph would have
    /// folded, a third more time per bytecode than `body_share`.
    pub quick_body_share: u64,
    pub quick_compile_permille: u64,
    /// The divisor of the entries and the interpreter time so far that gives the credible lower
    /// bound of those to come, where the decision (a compile) is irreversible.
    pub remaining_divisor: u64,
    /// Nanoseconds the plan of a lane body (inlining, proofs, lowering to IR) takes per IR
    /// instruction on the program's own thread (measured 1.46 us on Box2D): a fixed price on its
    /// work, none of which overlaps the program as a compile on the code generator's thread does.
    pub plan_ns_per_ir: u64,
}

/// The loop tier (OSR regions at backward jumps).
pub struct Loops {
    /// The backward jumps a loop takes in the interpreter before the tier model weighs its
    /// compile (`loop_model`): a resource and correctness floor, enough that the call sites of
    /// its body have linked their targets (which the region inlines) and its entry facts are
    /// observed. The model asks more where the compile does not yet pay.
    pub warmup_taken: u32,
    /// IR instructions a bytecode of a loop's span compiles to, which prices the compile before
    /// it runs (its own census replaces the guess in the learned cost per IR instruction).
    pub ir_per_bytecode: u64,
    /// The weight of the prior that a site's native entries repay themselves, in entries: the
    /// site's measured runs outweigh it as they mount (`loop_model::repaid_entries`), and it stops
    /// entering where its entries cost more than the iterations they ran save.
    pub prior_runs: u64,
    /// Runs that leave at one operation before the site compiles again with that operation's
    /// int32 speculation dropped (`LoopTier::left_at`): a sum that overflows on most runs
    /// (SHA-256's rounds) is a double's, and one that overflowed once is not.
    pub widen_after_leaves: u16,
    /// Compilations a site may make: each after the first widens a value the last one held as
    /// an `i32`, and a region has few such values.
    pub max_compilations: u32,
}

/// The frameless lane-body tier (`LaneView::tier_lane`).
pub struct LaneBody {
    /// The entries a function makes before a body it dropped specializes again, and the executions a site's
    /// record is credited with at planning (`SiteEvidence::of`): enough that its call sites have linked their
    /// targets, which the body inlines, and that only a function called repeatedly pays for compiling one.
    pub warmup_entries: u16,
    /// The entries a function makes before its lane body specializes (`LaneBody::warmup`). Its
    /// whole-function body (`Vm::base_body_work`) is stitched from stencils in microseconds, with
    /// no register allocator or code generator thread to pay for: a few entries show a function's
    /// parameters their types (the int32s its entry rows assume).
    pub(crate) base_entries: u16,
    /// The share of a body's runs, in percent, its leaves may reach, from `reoptimize_exits`
    /// leaves on, before it specializes again.
    pub reoptimize_share: u8,
    /// The runs after which a body that no more recompile may change, and that left more than
    /// `retire_share` percent of them, stops being entered: it pays its entry and its exit for
    /// work the lane does anyway.
    pub retire_after_runs: u16,
    pub retire_share: u8,
    /// The leaves after which a body specializes again from the feedback its sites hold then:
    /// a region compiled while its call graph warmed keeps leaving at sites whose targets came
    /// later, the deoptimization that reoptimizes. Each recompile doubles it, as JSC's exit
    /// threshold backs off, and `max_recompiles` bounds it.
    pub reoptimize_exits: u16,
    pub max_recompiles: u8,
    /// The most compiles of one function's body from its entry: a request of another plan past
    /// them is declined, so what each came to is the last that holds.
    pub(crate) max_compiles: u8,
    /// The same for each loop entry (OSR) of a function: its own budget, which the entry
    /// compiles of the function do not draw on and which they do not exhaust.
    pub(crate) max_osr_compiles: u8,
    /// The most bodies of one function lifecycle edges may discard before it runs in the lane
    /// for good: past them a compile costs more than its runs regain.
    pub max_lifetimes: u8,
    /// The times a function specializes again because a callee published its body
    /// (`LaneView::respecialize_callers`): each makes more of its calls direct, and the bound
    /// ends the exchange between functions that call each other. One: a second and third
    /// respecialization cost more compile than their direct calls regained (deltablue at 120
    /// runs: total Ir -2%, richards unchanged; Nov 18).
    pub max_callee_recompiles: u8,
    pub late_call_calls: u32,
    /// The longest callee body a unit or a call plan inlines (`staged::plan_entry`): each copy of it
    /// costs code and compile time at every call site, and short bodies (accessors, field updates)
    /// are where a call costs most relative to its work.
    pub max_inlined_instructions: usize,
    /// The most entries between looks for a compiling body's code, which start one entry apart
    /// and double (`LaneBody::Compiling`). A look costs a channel poll
    /// and the specialization's bookkeeping, some 300 instructions, at each backward jump of
    /// a hot loop while the code compiles (Richards' first body: 300 ms); the code waits at
    /// most this many entries once ready.
    pub compile_poll_interval: u16,
}

/// The per-function JavaScript tier: the numeric optimizing tier.
#[quench_macros::test_visible]
pub(crate) struct JsFunction {
    /// Prespecified looks for the Number-entry profile. Critical counts are the exact
    /// one-sided Binomial( n, 0.80 ) cutoffs at alpha = 0.05 / 4 per look. A union bound caps
    /// false promotion at 5% across looks for one function under a stationary Bernoulli model;
    /// it is not a VM-wide multiple-test bound.
    pub(crate) promotion_looks: [(u8, u8); 4],
}

/// The Wasm function and module tiers.
#[quench_macros::test_visible]
pub struct Wasm {
    /// Promote a Wasm function only after repeated interpreter entries, or the loop work of as
    /// many (`backedges_per_entry`). Wasm signatures and bytecode are fixed, so this is a
    /// hotness gate.
    pub(crate) promotion_entries: u8,
    /// The backward jumps a lane run of a Wasm function counts as one interpreter entry toward
    /// `promotion_entries`: a loop of this many iterations does at least the work of an entry
    /// through a short call, so a function entered rarely but looping hot promotes after
    /// `promotion_entries` such stretches.
    pub backedges_per_entry: u32,
    /// The size, in bytecodes, up to which a Wasm module compiles whole at its first entry
    /// rather than starting in the interpreter: compiling it costs about what
    /// `WasmModuleCompile::after` would have spent interpreting it, so waiting buys nothing.
    /// Whole compiles take 3-7 us a bytecode (Linux x86_64): quicksort-wasm, 2,412, compiles in
    /// 16 ms and lost 13% of its JetStream Score waiting; source-map's module, 12,971, takes
    /// 67 ms, which its one short parse never repays.
    pub(crate) eager_module_bytecodes: usize,
}

/// The prototype links a specializer unrolls a staged walk over (`Stage::walk_prototypes`): an
/// instance, its class chain and `Object.prototype` end within it, and each link is a block of
/// code, so a longer chain is the VM's residual rather than more code.
pub const PROTOTYPE_UNROLL_LINKS: u32 = 4;

/// The distinct cases (shapes, callees, targets) a site's feedback keeps before it widens to
/// the generic case: the width of every polymorphic cache and of each guarded switch a tier
/// specializes a site into. One bound for every lattice of site feedback.
pub const POLYMORPHISM: usize = 4;
/// What a speculated fact costs and saves, in nanoseconds, from which a site's break-even rate
/// derives (`site_posterior::break_even`) with the posterior's quantile (`tier-decision-rule-v1`
/// section 4). Per execution a speculating read pays `guard_read_ns` when the fact holds and
/// `guard_exit_ns` (the leave, the interpreter's replay and the re-entry) when it does not; the
/// in-place generic read (`field_probe`) pays `probe_read_ns` either way. Speculation wins when
/// `p (probe - guard) > (1 - p) (exit - probe)`, so the break-even rate is
/// `(exit - probe) / (exit - guard)`.
pub struct Speculation {
    pub guard_read_ns: u32,
    pub probe_read_ns: u32,
    pub guard_exit_ns: u32,
    /// The standard-normal deviate of the posterior's lower 5% quantile: the Beta's quantile is
    /// taken as mean minus this many standard deviations (conservative for a skewed Beta).
    pub lower_quantile_z: f64,
}

/// A guarded read is a load and a compare; the probe is the VM cache's hit path; an exit costs
/// the region entry and exit plumbing (`Priors::region_entry_ns`, 140 ns) and the replayed
/// instructions of the leave.
pub const SPECULATION: Speculation = Speculation {
    guard_read_ns: 1,
    probe_read_ns: 6,
    guard_exit_ns: 200,
    lower_quantile_z: 1.645,
};
/// The trips a loop is assumed to take, in weighing the call sites it holds (`lane_unit`'s
/// inlining plan), before a native run of it has measured its mean: enough that a site in a loop
/// outweighs one outside it, and that nesting orders deeper sites first.
pub const ASSUMED_LOOP_TRIP: u64 = 8;

/// The rows a VM's tier controllers read, held by the VM from its construction: the measured
/// thresholds a process runs by, or the floor row, which makes every eligible site compile on
/// its first chance, so a Test262 run and the tier differential check each tier against the
/// interpreter. Code compiled under a row takes it as a Static fact (`VmFacts::tiers`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TierRows {
    Measured,
    Floor,
}

impl TierRows {
    /// The rows a process starts with: the floor under a `tier-stress` build, the measured otherwise.
    #[quench_macros::test_visible]
    pub(crate) const PROCESS: Self = if cfg!(feature = "tier-stress") {
        Self::Floor
    } else {
        Self::Measured
    };

    /// The rows a VM made now holds: `PROCESS`, or the floor rows under `QUENCH_DEV=floor-rows`,
    /// admitting every compile where a test forced it.
    pub(crate) fn made() -> &'static Tiers {
        #[cfg(any(test, feature = "test-support"))]
        if FORCED_ADMISSION.get() {
            return &ADMITTING;
        }
        if crate::trace::Dev::FloorRows.on() {
            return &FLOOR;
        }
        Self::PROCESS.table()
    }

    #[quench_macros::test_visible]
    pub(crate) fn table(self) -> &'static Tiers {
        match self {
            Self::Measured => &MEASURED,
            Self::Floor => &FLOOR,
        }
    }
}

impl LaneBody {
    /// The compiles allowed a function's whole body, or of one of its loop entries (OSR).
    pub fn compile_bound(&self, osr: bool) -> u8 {
        if osr {
            self.max_osr_compiles
        } else {
            self.max_compiles
        }
    }

    /// The entries before a function's body specializes in this process's mode.
    pub fn warmup(&self) -> u16 {
        self.base_entries
    }
}

impl Tiers {
    /// The searches a regexp program runs interpreted before the stencil tier stitches it
    /// (`regexp_native::stitch`), where the mode runs that tier below Cranelift: the Cranelift
    /// threshold over what a stitch saves against a compile. Stitching costs about a fiftieth of
    /// a Cranelift compile (V8-v7-shaped patterns, 2026-11-24: 175K instructions against 9.4M),
    /// so it pays after a fiftieth of the searches; a thirty-second leaves room.
    pub fn regexp_stitch_runs(&self) -> u32 {
        (self.regexp_native_runs / REGEXP_STITCH_DIVISOR).max(1)
    }

    /// The length a body without loops or calls needs for one entry to pay in the lane body
    /// `tier` compiles: none where every eligible compile is admitted (`Tiers::admits_all`), so
    /// a fixture too short to repay one still gets its body. Each tier asks the entry's crossing
    /// (`body_entry_ns`, the one entry driver's) over the interpretation its code saves per
    /// bytecode (`Priors::repaying_length`): a stencil body keeps `base_body_share` of it, a
    /// Cranelift body `body_share`.
    pub fn amortizing_instructions(&self, tier: Tier) -> usize {
        if self.admits_all {
            return 0;
        }
        match tier {
            Tier::Base => self.priors.repaying_length(self.priors.base_body_share),
            Tier::Ahead => self.priors.repaying_length(self.priors.body_share),
        }
    }
}

impl Priors {
    /// The fewest straight-line bytecodes whose interpretation, less the `share` per mille code
    /// still takes of it, covers a body's entry (`body_entry_ns`): shorter, no entry repays itself.
    pub(crate) fn repaying_length(&self, share: u64) -> usize {
        let saved = (self.interpreter_ns * (PER_MILLE - share)).max(1);
        (self.body_entry_ns * PER_MILLE).div_ceil(saved) as usize
    }
}

/// The tier that compiles and publishes lane bodies: BaseJIT's stencil bodies, the only run-time tier.
pub fn body_tier_in_lane() -> Tier {
    Tier::Base
}

/// The base a share in percent is a share of.
pub const PERCENT: u64 = 100;

/// The rows code compiled for no particular VM is compiled under (`VmFacts::STATIC`).
pub const STATIC_ROWS: &Tiers = &MEASURED;

/// Whether a general loop may enter a JS tier. A parameter-initialization run (`stops`)
/// observes every PC up to its stop, and a tier would run past it.
#[inline(always)]
pub(crate) const fn tiers_enter(stops: bool) -> bool {
    crate::DYNAMIC_EXECUTION_ENABLED && !stops
}

/// What a memory policy lets the tiers compile.
pub struct PolicyTiers {
    /// The Cranelift opt level loop regions compile at, or `None` where no loop region
    /// compiles. Region compilation is the largest transient allocation of a `--jit` run:
    /// regalloc2's state and the code pages of the compiler and of the region.
    ///
    /// Memory-first compiles no loop region, on the owner's direction of 2026-10-24 (TOD-123:
    /// memory-first may trade Score for memory under `--jit`). The per-function tier, which
    /// this leaves running, kept Richards, RayTrace and EarleyBoyer `--jit` below their
    /// interpreted peaks. NavierStokes `--jit` peaked at 7468 KiB compiled and 3988
    /// interpreted, Crypto at 4000 and 3128 (static BOLT x86_64, memory-first, median of 5,
    /// 2026-10-24). Compiling at `none`, without the e-graph pass, saved only 576 KiB on
    /// Crypto and 648 on NavierStokes (`tod137-loop-tier-opt-level-…`).
    pub loop_tier: bool,
    /// Whether the JavaScript function tiers (the per-function tier and the loop tier's site
    /// analysis) compile. Memory-first compiles none, on the
    /// owner's direction that it may trade Score for memory under `--jit` (TOD-123). Under
    /// memory-first their code and regalloc2 state set the `--jit` peaks: the function tiers
    /// took V8-v7 Crypto `--jit` from 3220 to 5496 KiB (median, bolted static x86_64).
    /// With both off, every V8-v7 `--jit` row peaked 84-380 KiB lower, at its no-JIT level.
    /// Scores moved both ways: EarleyBoyer +125%, Splay +15%, RayTrace +11%, NavierStokes +8%,
    /// but DeltaBlue -9%, Richards -7%, RegExp -7% (same unbolted static binary, 5 runs,
    /// 2026-10-24).
    pub(crate) js_function_tiers: bool,
}

/// One row per memory policy, in `MemoryPolicy` order.
const BY_POLICY: [PolicyTiers; crate::MemoryPolicy::ALL.len()] = [
    PolicyTiers {
        loop_tier: true,
        js_function_tiers: true,
    },
    PolicyTiers {
        loop_tier: false,
        js_function_tiers: false,
    },
];

/// The one tier predicate: whether any of `tiers` may run for a function under `policy` and the
/// process's JIT mode (`jit_mode::tiers_allowed`).
#[inline]
pub fn tier_may_run(policy: crate::MemoryPolicy, tiers: &[crate::jit_mode::Tier]) -> bool {
    by_policy(policy).js_function_tiers && crate::jit_mode::tiers_allowed(tiers)
}

/// What `policy` lets the tiers compile.
pub const fn by_policy(policy: crate::MemoryPolicy) -> &'static PolicyTiers {
    &BY_POLICY[policy as usize]
}

// Lane entry (dispatch_fast): the runs a lane entry must repay
/// The shortest straight-line lane run the general loop enters. Entering
/// builds the lane context and memory view, which one or two lane
/// instructions do not repay: on V8-v7 fixed work, three keeps every
/// JavaScript benchmark within one percent of the general path or better
/// (one and two cost DeltaBlue three percent), and leaves Wasm loops,
/// whose runs are long, unchanged.
pub const LANE_ENTRY_MIN_RUN: usize = 3;

/// `LANE_ENTRY_MIN_RUN` in a function with no loop the lane runs whole: each call the
/// general loop makes into it enters the lane anew, so a run must repay a fresh lane
/// context.
pub const LANE_ENTRY_MIN_CALL_RUN: usize = 8;

// Loop sites (dispatch_fast/loop_body, loop_runs, loop_kernel): body planning, entry backoff, kernel floor
/// The bodies a loop site plans, each from its predecessors' leaves.
pub const LOOP_BODY_ATTEMPTS: u8 = 4;

/// The runs of a loop's body that leave inside the loop before the next body plans around them.
pub const LOOP_BODY_REOPTIMIZE: u16 = 16;

/// The share of a loop body's runs, in percent, that may leave inside the loop for it to stay.
pub const LOOP_BODY_KEEP_SHARE: u64 = 10;

/// The widest backoff after declined entries: `2^16 - 1` entries pass untried between attempts.
pub const MAX_ENTRY_BACKOFF: u32 = 16;

/// The fewest iterations worth a kernel's entry.
pub const KERNEL_MIN_TRIP: u64 = 16;

/// Entries declined for too few iterations before the kernel stands down for good.
pub const KERNEL_SHORT_DECLINES: u32 = 64;

// Lane bodies: compile admission (compiled/lane_compile, lane_region, lane_unit)
/// The executable memory a lane body may take, a resource limit: the code and compile time a
/// hot loop's inlined call graph (Richards' ~900 instructions) costs. A larger body is planned
/// again with less inlined (`Vm::compile_lane_method`).
pub const LANE_BODY_MAX_CODE_BYTES: usize = 115 * 1024;

/// The code one ahead-of-time image body may take. An image compiles once, offline, into a file
/// the process loads: nothing of its cost is paid under a guest's warm-up, so the JIT's lane-body
/// limit (a warm-up resource bound) does not apply, and a body it would replan is instead part of
/// the image. The bound stays a resource limit: the image is loaded whole.
pub const AHEAD_BODY_MAX_CODE_BYTES: usize = 4 * LANE_BODY_MAX_CODE_BYTES;

/// The callee instructions one unit inlines in all, the region's budget: what a lane body's
/// code-size budget holds (`LANE_BODY_MAX_CODE_BYTES`), TurboFan's cumulative
/// inlining budget (`max_inlined_bytecode_size_cumulative`). The planner spends it on the call
/// sites by weight per instruction (`weights::select`).
pub const MAX_UNIT_INLINED_INSTRUCTIONS: usize =
    LANE_BODY_MAX_CODE_BYTES / LANE_BODY_CODE_BYTES_PER_INSTRUCTION;

#[cfg(any(test, feature = "test-support"))]
mod test_support;
#[cfg(any(test, feature = "test-support"))]
pub use test_support::*;
#[cfg(test)]
mod tests;

/// The machine bytes an inlined instruction of a lane body costs at most, with its guards and
/// exits: what a unit's instruction budget (`lane_unit::MAX_UNIT_INLINED_INSTRUCTIONS`) is
/// derived from its code-size budget by.
pub const LANE_BODY_CODE_BYTES_PER_INSTRUCTION: usize = 128;
