//! The numeric thresholds the tier controllers compare against, grouped by the controller that reads them.

// Lane bodies: history, recurrence and loop views (body_tier_in_lane, dispatch_frame, program_store)
/// The backward jumps a JavaScript activation takes in the general path before its function's
/// lane view is derived and the lane runs its loop (`Vm::note_back_edge`). Deriving a view
/// costs some hundreds of instructions per instruction of the function; a module body that
/// loops a few times (over its exports, say) ran faster without one.
pub(crate) const HOT_LOOP_BACK_EDGES: u16 = 16;

/// The loop work, in instructions its back edges span per instruction of the function, after
/// which a view-less activation derives its function's lane view (`HotLoop`). A view costs
/// some hundreds of instructions per instruction of the whole function, so a short loop in a
/// large body that runs once (a module body filling a table) ran
/// faster without one. Measured in instructions, warm compile cache, against deriving at
/// `HOT_LOOP_BACK_EDGES` alone (x86_64 VM, 2026-10-26): @babel/core -11.0% (one: +0.9%,
/// four: -9.9%), and within 0.2% on schema-utils, axios, semver, ajv, eslint, jiti, undici
/// and source-map.
pub(crate) const LANE_VIEW_LOOP_PAYBACK: u32 = 8;

/// The entries and the milliseconds of warming past which a function specializes by its
/// recurrence alone (`LaneView::recurrent`).
pub const RECURRENT_ENTRIES: u32 = 16;

/// The completed handler runs of a body per credit to the callees it calls natively: a callee's
/// completions inside those runs are bounded by the caller's, so the credit lags by fewer than this.
pub const NATIVE_CREDIT_RUNS: u64 = 64;

pub const RECURRENT_TICKS: u32 = 256;

/// The most times a dropped body doubles the warm-up of the next.
pub const MAX_DOUBLINGS: u8 = 7;

/// The runs a function makes on the general path before it derives its lane view, which costs
/// about a thousand instructions per bytecode instruction, so a function that runs fewer times
/// costs no view. Measured in instructions against deriving at the second run: four takes 3.3%
/// from the jiti npm scenario (Babel's many functions that run a few times) and 0.1-0.6% from
/// semver, ajv, Babel, color-convert and typescript-eslint; eight adds at most 0.3%.
pub(crate) const LANE_VIEW_DEFERRED_RUNS: u8 = 4;

// OSR loop regions: compile admission (compiled/osr_loop, osr_compile)
/// The most instructions a region spans. Native code polls termination only at backward
/// jumps, so the bound keeps compile time and code size proportional to small loop bodies.
pub const MAX_REGION_INSTRUCTIONS: usize = 512;

/// The most registers, captures and arrays a region names, bounding entry guards and the
/// entry record.
pub const MAX_REGION_REGISTERS: usize = 128;

pub const MAX_REGION_ARRAYS: usize = 8;

pub const MAX_REGION_CAPTURES: usize = 16;

pub const MAX_REGION_FIELDS: usize = 16;

pub const MAX_REGION_FIELD_STORES: usize = 16;

// Compiled code budgets (compiled.rs): roots, threaded copies, unrolling, Wasm in flight, lane entry
pub const MAX_JIT_ROOT_FUNCTIONS: usize = 128;

pub const MAX_JIT_ROOT_BYTECODES_PER_FUNCTION: usize = 80_000;

pub const MAX_JIT_ROOT_CODE_BYTES: usize = 2 * 1024 * 1024;

/// A selective root may include a few hot callees learned from earlier
/// indirect-call executions. Keep the profile-guided closure bounded so one
/// polymorphic module cannot turn a tier promotion into eager compilation.
pub const MAX_JIT_PROFILED_INDIRECT_TARGETS: usize = 8;

pub const MAX_JIT_TIER_BYTECODES_PER_FUNCTION: usize = 2_048;

/// Instructions a threaded copy may repeat between a constant's jump and the
/// branch table the constant decides; bounds the code each copy adds. A
/// dispatch copy repeats its table too, which counts as its edges: TSF's
/// 290-way state table, copied at each of its 503 jumps, compiled one
/// function to 10.6 MB of edge moves (3.5 s, 220 MiB peak); charged by its
/// edges it compiles in 0.1 s.
pub const THREAD_BUDGET: usize = 16;

/// Instructions all copies of an unrolled loop body may hold together, and the most copies.
/// A body of up to a fourth of the budget runs as four copies: one interrupt check, one back
/// edge and one set of loop-carried moves per four iterations (V8's optimizing tier unrolls
/// small innermost Wasm loops for the same reasons); a body of more than half of it is not
/// unrolled.
pub const UNROLL_BUDGET: usize = 48;

pub const MAX_UNROLL_FACTOR: usize = 4;

/// The Cranelift IR instructions the compile workers may hold at once, queued and compiling,
/// under each memory policy (`MemoryPolicy`). Every worker holds its function's whole IR and
/// Cranelift's working set grows with it, so the parallel compile of a whole module peaks
/// with the functions in flight; a function heavier than the bound compiles alone. A bound
/// on the count of queued functions did not move the peak (one queued per worker instead
/// of two, memory-first `--jit`, tsf-wasm 43.5-44.5 MB either way).
/// Memory-first bounds them at 50,000, about a third of tsf-wasm's 157k (its largest function
/// 53.6k). JetStream `--jit`, memory-first, unpinned x86_64, 4 cores, median of 6,
/// 2026-10-27: tsf-wasm max RSS 46.6 -> 42.0 MB, Score 23.2 -> 22.1, First 11.2 -> 10.0;
/// sqlite3-wasm 73.6 -> 58.4 MB, Score 16.7 -> 16.2, First 2.96 -> 2.80. Throughput keeps
/// every worker fed (unbounded; the same rows, median of 8, were unchanged).
pub const WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT: [Option<usize>; crate::MemoryPolicy::ALL.len()] =
    [None, Some(50_000)];

/// `compiled`'s body run directly on `arguments`, its parameters, when each is a Number
/// its guards admit: the call a known callee makes without a frame (`js_jit_compiled_call`).
/// The lane records a loop-free body runs below which a frameless activation is cheaper than
/// the JavaScript tier's native entry of it. A direct native entry (the tier prologue row (`PrologueFrame::tier_prologue`),
/// `direct_call`, the shared entry) costs about 380 machine instructions past the
/// activation, and a lane record about 20 (callgrind, typescript-lib under `--jit`,
/// 2026-10-28: 9.7M native entries of 3- to 12-instruction predicates such as
/// `isLineBreak`), so a body shorter than this cannot recoup its entries.
pub const JS_TIER_LANE_ENTRY_RECORDS: usize = 20;

// Program JIT admission and clocks (program_store): artifact and mapped-byte budgets, Wasm module compiles
pub(crate) const JS_JIT_MAX_FUNCTIONS: usize = 64;

// Executable mappings were once page-rounded. A 64 KiB cap then admitted only
// sixteen tiny JS artifacts on 4 KiB systems, starving later high-frequency
// helpers; the function-count cap still bounds artifact proliferation.
pub(crate) const JS_JIT_MAX_MAPPED_BYTES: usize = 512 * 1024;

pub(crate) const WASM_JIT_MAX_TIER_ROOTS: usize = 32;

/// How often, in work, a selective module reads the clock for `WasmModuleCompile::after`:
/// often enough that a 20 ms bound lands within a few interpreted calls, rarely enough that
/// the clock stays off an interpreted call's path.
pub(crate) const WASM_JIT_MODULE_CLOCK_INTERVAL: u32 = 16;

pub(crate) const WASM_JIT_MAX_TIER_MAPPED_BYTES: usize = 4 * 1024 * 1024;

/// The eager artifacts of Wasm modules together. A module's eager artifact is all of its code
/// at once, compiled before its first call: held to the shared ceiling, a module larger than
/// it compiled and was then discarded, leaving every function interpreted and promoting hot
/// roots one by one into a tier budget that filled (sqlite3-wasm, a 5.2 MiB artifact: Score
/// 0.61 against 12.29 kept, first iteration 17.3 s against 3.3 s; max RSS unchanged at 100
/// MiB, JetStream 3 `--jit`, Linux x86_64, 2026-10-24). This bounds a VM's eager Wasm code
/// to a few large modules.
pub(crate) const WASM_JIT_MAX_BASELINE_MAPPED_BYTES: usize = 32 * 1024 * 1024;

/// One VM-local admission ceiling shared by JS and Wasm artifacts.
pub(crate) const JIT_MAX_ARTIFACTS: usize = JS_JIT_MAX_FUNCTIONS + WASM_JIT_MAX_TIER_ROOTS;

pub(crate) const JIT_MAX_MAPPED_BYTES: usize = WASM_JIT_MAX_TIER_MAPPED_BYTES;

/// The share of a module's bytecodes, in per mille, its whole compile must hold code for to be
/// kept. Below it most calls cross between native code and the interpreter, and each crossing
/// (a general-path activation, a callout) costs more than the native function saves: the Wasm
/// GC modules of JetStream 3 (j2cl-box2d, Dart-flute) compile a few tiny leaves and run 10-40%
/// slower than with no JIT.
pub(crate) const WASM_MODULE_MIN_COVERAGE: usize = 500;

/// The fewest functions a module has for its whole compile's coverage to be weighed: a smaller
/// module compiles in microseconds and makes few crossings, whatever it holds.
pub(crate) const WASM_MODULE_WEIGHED_FUNCTIONS: usize = 64;

// Native graph, regexp and JS region compile budgets (native_graph, regexp_native, js_compiled)
/// The largest native search, in bytes of machine code.
pub const REGEXP_NATIVE_MAX_CODE_BYTES: usize = 256 * 1024;

// Keep native regions short so an interpreter interrupt cannot be delayed by a large body.
pub const JS_COMPILED_MAX_INSTRUCTIONS: usize = 256;

pub const JS_COMPILED_MAX_REGISTERS: usize = 256;

pub const JS_COMPILED_MAX_CODE_BYTES: usize = 64 * 1024;

/// The analysis work a residual compile may spend per bytecode instruction of the program before it declines
/// (`aot::residual::kinds::analyze`): a unit is one value of a state the solve visits. A declined compile runs the
/// engine, so the budget's only purpose is that a refusal costs time and memory linear in the program. Measured on
/// the V8-v7 programs (Dec 5 2026), the costliest accepted analysis spends 15.7K per instruction (deltablue); this
/// is twice that. earley-boyer spent 96.6K before declining, at 628 MB peak.
pub const RESIDUAL_WORK_PER_INSTRUCTION: u64 = 32 * 1024;

/// The state values one function's residual solve may hold, per bytecode instruction of the program: its states
/// keep a value per slot per pc, so a function with many slots and many pcs (a module body declaring hundreds of
/// bindings) holds their product, quadratic in the program. Past this the compile declines before it allocates
/// them. Measured on the V8-v7 programs (Dec 5 2026), the whole program's states hold 2.5 to 54 values per
/// instruction; earley-boyer's module body alone held 472 (967 slots at 6,848 pcs, 212 MB).
pub const RESIDUAL_STATE_VALUES_PER_INSTRUCTION: u64 = 128;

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

/// The machine bytes an inlined instruction of a lane body costs at most, with its guards and
/// exits: what a unit's instruction budget (`lane_unit::MAX_UNIT_INLINED_INSTRUCTIONS`) is
/// derived from its code-size budget by.
pub const LANE_BODY_CODE_BYTES_PER_INSTRUCTION: usize = 128;
