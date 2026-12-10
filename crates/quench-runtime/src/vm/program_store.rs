use super::wtf16::JsString;
use crate::Value;
use crate::bytecode::ResidualProgram;
use crate::heap::{PromotionAge, WeakHandle};
use crate::vm::EngineLaneView;
use crate::vm::tier_policy::{TierRows, Tiers};
use residual::{EncodedResidual, Residual};
use rustc_hash::FxHashMap;
use std::rc::{Rc, Weak};

/// The spacing of the context epochs each store starts from, so no two stores share one.
const CONTEXT_EPOCH_STRIDE: u64 = 1 << 40;

mod chunks;
mod eval_cache;
mod js_jit_report;
pub mod lane_publication;
mod loops;
mod residual;
mod root_constants;
mod snapshot;
mod tier_census;
mod wasm_tier;
#[quench_macros::test_visible]
pub(super) use wasm_tier::WasmTierState;

use crate::vm::tier_policy::{
    JIT_MAX_ARTIFACTS, JIT_MAX_MAPPED_BYTES, JS_JIT_MAX_FUNCTIONS, JS_JIT_MAX_MAPPED_BYTES,
    LANE_VIEW_DEFERRED_RUNS, WASM_JIT_MAX_BASELINE_MAPPED_BYTES, WASM_JIT_MAX_TIER_MAPPED_BYTES,
    WASM_JIT_MAX_TIER_ROOTS, WASM_JIT_MODULE_CLOCK_INTERVAL, WASM_MODULE_MIN_COVERAGE,
    WASM_MODULE_WEIGHED_FUNCTIONS,
};

mod entry_calls;
mod js_jit_call_sites;
mod js_jit_entry_records;
mod js_tier_state;
mod lane_views;
mod module_records;
mod reclaim_store;
mod regexp_literal_cache;
pub(crate) use regexp_literal_cache::RegExpArgumentShare;
mod script_identity;
mod wasm_signature_records;
mod wasm_tier_slots;

mod code_budget;
mod entry_facts;
mod handoff_tiers;
mod js_jit_counters;
mod lane_view_cells;
mod tier_managers;

use code_budget::*;
use entry_facts::*;
pub use handoff_tiers::HandoffTiers;
pub use js_jit_counters::*;
pub use lane_view_cells::*;
pub use tier_managers::*;
// Tier observations include dynamically generated functions across all retained
// programs. Web-SSR exposes more than 1,300 functions in one VM; keep a fixed
// metadata bound large enough to observe that workload without changing the
// independent compiled-artifact or executable-memory budgets.
const JS_JIT_MAX_TRACKED_FUNCTIONS: usize = 2048;
const JS_JIT_MAX_DIAGNOSTIC_FUNCTIONS: usize = 4096;
const JS_JIT_MAX_REJECTED_FUNCTIONS: usize = 4096;
const JS_JIT_REJECTION_DIAGNOSTIC_ENTRIES: u64 = 32;
/// When a Wasm module running under `--jit` compiles whole (`WasmModuleTier`). It starts in
/// the interpreter with its hot roots promoted, so a module used briefly pays only for them;
/// one that runs long gets the code eager compilation would have made at its first entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WasmModuleCompile {
    /// The work (`WasmModuleTier::Selective`) at which the module compiles.
    work: u32,
    /// The time since the module's first work after which its next entry compiles it, for a
    /// module whose work the counts undersell.
    after: std::time::Duration,
}

impl WasmModuleCompile {
    /// The default (npm's adaptive policy). source-map 0.7.4, one parse and lookups through
    /// its Wasm consumer, best CPU ms of 3, eager / this / selective without escalation:
    /// 100 mappings 160 / 38 / 38; 300: 171 / 154 / 45; 2,000: 266 / 261 / 151 (its module,
    /// 13k bytecodes, compiles whole in 67 ms, which a short parse never repays; work alone,
    /// without the time bound, compiles it at 300 mappings too). JetStream 3 --jit, eager
    /// (one round) / this (median of 3): argon2 55.9 / 51.5, gcc-loops 78.0 / 68.3, quicksort
    /// 106.6 / 88.8, tsf 28.0 / 29.3, zlib 35.6 / 33.0 (Linux x86_64, 4 vCPU, 2026-10-27).
    pub(super) const ADAPTIVE: Self = Self {
        work: 4096,
        after: std::time::Duration::from_millis(20),
    };
    /// Never compile whole: hot roots only (`QUENCH_DEV=wasm-selective`, for A/B runs).
    const NEVER: Self = Self {
        work: u32::MAX,
        after: std::time::Duration::MAX,
    };
    /// Compile at the first entry, as eager compilation does: a conformance run that
    /// exercises every module's compiled code, and tests of module-wide code.
    pub(super) const EAGER: Self = Self {
        work: 1,
        after: std::time::Duration::ZERO,
    };

    fn due(self, work: u32, since_first: std::time::Duration) -> bool {
        work >= self.work || since_first >= self.after
    }
}

struct ProgramEntry {
    residual: Residual,
    wasm_signatures: Option<Rc<crate::wasm::WasmSignatures>>,
    /// Its materialized constants, with room for those its first-call chunks append, which
    /// never move them (`AppendVec`).
    constants: crate::bytecode::append_vec::AppendVec<Value>,
    /// The elements of the constant array literals that ran, by their first constant: few
    /// programs run any, so a table dense over every constant touched a page per 256 of them
    /// for nothing (an indirect eval of a 2 MB bundle, every load).
    const_arrays: FxHashMap<u32, crate::heap::ArrayElements>,
    /// The source texts `Function.prototype.toString` made, by function; the table ends at the
    /// highest function printed.
    function_sources: Vec<Option<Value>>,
    /// Each RegExp literal site's record, shared by every object it evaluates to.
    regexp_literals: Vec<Option<Rc<crate::heap::RegExpMeta>>>,
    /// The one object each receiver-only literal site evaluates to while it cannot escape
    /// (`RegExpLiteralSite::receiver`, `Vm::regexp_literal_receiver`).
    regexp_receivers: Vec<Option<Value>>,
    /// The one object each callee-argument literal site shares while it cannot escape
    /// (`Vm::regexp_literal_argument_of`).
    regexp_arguments: Vec<Option<RegExpArgumentShare>>,
    module_environment: Option<Value>,
    import_meta: Option<Value>,
    module_imports: Vec<(u16, ModuleImport)>,
    /// Each root slot's rule, derived from the residual and `module_imports` on first read.
    root_slots: std::cell::OnceCell<Box<[crate::bytecode::RootSlotRule]>>,
    /// Whether every root slot is the binding itself (`ProgramStore::root_slots_are_bindings`),
    /// derived with `root_slots`.
    root_bindings: std::cell::OnceCell<bool>,
    /// Its root slots written once, the read records that keep their values, and how many
    /// runs its root has made.
    root_constants: root_constants::RootConstants,
    module: bool,
    /// Per-function lane views, derived from the residual on first lane entry.
    views_in_lane: LaneViews,
    /// Per Wasm function a collection found on the stack: the live registers holding raw
    /// words at each pc (`raw_webs::raw_live`), `None` for a function with no raw op.
    raw_masks: std::cell::RefCell<Vec<Option<Option<Rc<crate::compile::liveness::RegisterMasks>>>>>,
    /// Per function: what the JavaScript tier found at its entries (`js_entry_facts`).
    js_entry_facts: JsEntryFactsTable,
    /// Per function: the runs it has made without its lane view (`entry_lane_view`,
    /// `call_may_derive_in_lane`), up to `LANE_VIEW_DEFERRED_RUNS`.
    lane_deferred: Vec<std::cell::Cell<u8>>,
    /// The program's compiled functions, once the compiled mode first calls
    /// one; `Some(None)` records that none compile.
    compiled: Option<Option<Rc<crate::vm::engine_types::CompiledProgram>>>,
    /// Frontend-specific hotness state and compiled artifacts, indexed by function, owned
    /// by one VM-local tier manager.
    jit_tiers: JitTierManager,
    /// The environment the program's root body evaluates in.
    scope: ProgramScope,
    /// Source provenance is independent of the root binding environment.
    origin: CompilationOrigin,
    /// The Script or Module an eval program's code belongs to, which resolves
    /// its `import()` specifiers; `None` for a program that is its own.
    script_or_module: Option<Rc<str>>,
    /// Dynamic code (eval, `Function`, host scripts): reclaimed once nothing
    /// can run it, with the footprint the collector was charged for it
    /// (`ProgramFootprint`). The main program and modules stay for the realm's life.
    reclaimable: Option<usize>,
    /// The reclamation pass current at insertion.
    pass: u64,
    /// The minor collections that must still trace its root values, which changed since a
    /// collection last traced them: one per minor collection a young value survives before
    /// it is old (`PromotionAge`). A minor collection traces only such programs: what one
    /// promoted stays marked until the next full collection, which traces every program.
    minor_root_traces: u8,
}

pub(super) const ANONYMOUS_EVAL_ORIGIN: &str = "eval at <anonymous>";

#[derive(Clone)]
pub(super) enum CompilationOrigin {
    Source,
    /// Execution state in another realm of one logical host Script.
    SharedScript {
        source: ProgramId,
    },
    Eval {
        caller: Option<JsString>,
    },
    FunctionConstructor {
        caller: JsString,
    },
}

/// Where a stored program's root body evaluates, which decides whether its
/// by-name loads can only reach the global environment.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ProgramScope {
    /// As its kind dictates: Script code in the global environment.
    #[default]
    Own,
    /// An eval program evaluated in the global environment (indirect eval or a
    /// host script), whose names resolve as script code's do.
    Global,
    /// A sloppy direct eval of global code: it declares global variables but
    /// still sees its caller's lexical scope.
    GlobalVariables,
    /// A sloppy direct eval in a function's or module's scope: its variables
    /// belong to its caller's variable environment.
    Caller,
    /// A first-call chunk of a function of code whose names resolve through its environments:
    /// its own root declares nothing, and its by-name loads reach what its stub's do.
    Enclosed,
}

#[derive(Clone, Copy)]
pub enum ModuleImport {
    Value(Value),
    Binding(ProgramId, u16, Value),
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProgramId(u32);

impl ProgramId {
    pub const MAIN: Self = Self(0);

    fn from_index(index: usize) -> Option<Self> {
        u32::try_from(index).ok().map(Self)
    }

    #[inline(always)]
    fn index(self) -> usize {
        self.0 as usize
    }

    #[inline(always)]
    pub const fn raw(self) -> u32 {
        self.0
    }

    #[inline(always)]
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
}

struct OwnedScript {
    owner: Weak<crate::api::CompiledScriptState>,
    instances: Vec<(WeakHandle, ProgramId)>,
}

#[quench_macros::test_visible]
pub struct ProgramStore {
    /// Weak native-call proofs: the published bodies that call callees, whose publications root those callees.
    native_call_bindings: std::cell::RefCell<Vec<lane_publication::NativeCallBinding>>,
    /// The bodies published by what they compile from (`lane_publication::LaneKey`).
    /// The compiles each body or loop entry has had (`lane_publication::LaneKey`'s first three).
    lane_compiles: std::cell::RefCell<std::collections::BTreeMap<(u32, u32, Option<u32>), u8>>,
    /// The IR size of the last lane plan from each entry of each function (`Vm::start_lane_method`):
    /// what deciding the next compile's worth from costs, before planning it again.
    lane_plan_ir: std::cell::RefCell<std::collections::BTreeMap<(u32, u32, Option<u32>), usize>>,
    lane_installed: std::cell::RefCell<
        std::collections::BTreeMap<
            lane_publication::LaneKey,
            Weak<crate::vm::engine_types::PublishedLaneMethod>,
        >,
    >,
    /// The ahead-of-time bodies the loaded files hold.
    ahead: std::cell::RefCell<Vec<Rc<crate::vm::engine_types::AheadImages>>>,
    /// Indexed by `ProgramId`; a reclaimed program leaves an empty slot, so an
    /// id never names another program.
    programs: Vec<Option<Box<ProgramEntry>>>,
    /// The id of each program `insert_shared` holds, by its code's address: `find_shared` is one
    /// probe, not a scan of every program (the Wasm boundary asks it per call).
    shared_ids: FxHashMap<usize, ProgramId>,
    /// Advanced by every change to a program the store holds or to the set it holds, and by
    /// the VM's changes to cache layouts and tables (`bump_context_epoch`): a program context
    /// derived at another epoch is derived again (`Vm::program_context`).
    context_epoch: u64,
    /// Weak compiled-script identities for global eval; contexts are supplied per call.
    global_eval_programs: FxHashMap<super::eval::eval_source::EvalSource, ProgramId>,
    /// Compiled direct evals by text and the caller facts the compilation reads.
    direct_eval_programs: FxHashMap<super::eval::eval_source::DirectEvalKey, ProgramId>,
    /// Strict direct evals by text and caller facts: a strict eval's program is its own Script
    /// per evaluation (its eval origin is not shared), so a later eval of the same text makes a
    /// new program over the latest one's code (`eval_cache.rs`).
    strict_direct_eval_code: FxHashMap<super::eval::eval_source::DirectEvalKey, ProgramId>,
    /// Indexed by the source program's `ProgramId`, like `programs`.
    owned_scripts: Vec<Option<OwnedScript>>,
    /// Completed reclamation passes; see `reclaim_unreferenced`.
    reclaim_passes: u64,
    /// Reclaimable programs inserted since the last reclamation pass.
    unchecked_reclaimable: usize,
    /// `settled_reclaimable_bytes`, as the last reclamation pass found it.
    settled_reclaimable_bytes: usize,
    /// The entry facts every function shares whose facts are all unset
    /// (`JsEntryFacts::is_unset`): most functions the tier
    /// watches, which had each held a copy (V8-v7 Crypto `--jit`: 32 -> 21 KiB at the heap's peak).
    no_entry_facts: Rc<crate::vm::engine_types::JsEntryFacts>,
    /// VM-local bounds for the optional JavaScript tier cache.
    js_jit_tracked_functions: usize,
    js_jit_tracking_exhaustions: u64,
    js_jit_rejected_functions: usize,
    /// Shared JS/Wasm executable-code cache admission and accounting.
    jit_code_cache: JitCodeCacheBudget,
    /// When a selective Wasm module compiles whole (`WasmModuleTier`).
    wasm_module_compile: WasmModuleCompile,
    /// Allocated only when opt-in JavaScript JIT diagnostics are requested.
    js_jit_diagnostics: Option<FxHashMap<(u32, u32), JsJitCounters>>,
    /// Whether the lane prologue specializes a declined function into a frameless lane
    /// body (`Vm::compile_lane_method`).
    js_jit_lane_methods_enabled: bool,
    /// The warming-entry clock a lane body's `recurrent` reads: one tick per entry a warming
    /// body counts, program-wide. A plain cell of the store the lane already reaches, where a
    /// thread-local read costs a `tlv_get_addr` call on every entry.
    warming_ticks: std::cell::Cell<u32>,
    #[cfg(any(test, feature = "test-support"))]
    js_entry_specializations_enabled: bool,
    js_jit_dataview_float64_get_entries: u64,
    js_jit_dataview_float64_set_entries: u64,
    /// What the tiers did in this VM (`Vm::tier_events`).
    tier_events: super::tier_events::TierEvents,
    /// The thresholds this VM's tier controllers read (`TierRows`), fixed at its construction.
    tiers: &'static Tiers,
}

/// The first context epoch of a new store. Each store's epochs start apart from every other's,
/// so a context derived from a store a snapshot or reset replaced never matches its successor's.
fn next_context_epoch_base() -> u64 {
    static STORES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    STORES.fetch_add(CONTEXT_EPOCH_STRIDE, std::sync::atomic::Ordering::Relaxed)
}

/// The whole-module wasm compile mode of a new store. TOD-191's correctness oracle may force hot
/// candidates past the payback model so guarded exits can be tested independently of profitability
/// (diagnostic only).
fn initial_wasm_module_compile() -> WasmModuleCompile {
    if crate::vm::engine_calls::jit_wasm_selective_enabled() {
        WasmModuleCompile::NEVER
    } else {
        WasmModuleCompile::ADAPTIVE
    }
}

impl Default for ProgramStore {
    fn default() -> Self {
        crate::jit_coverage::sample_this_thread();
        let tiers = TierRows::made();
        Self {
            native_call_bindings: Default::default(),
            lane_installed: Default::default(),
            ahead: Default::default(),
            lane_compiles: Default::default(),
            lane_plan_ir: Default::default(),
            programs: Vec::new(),
            shared_ids: FxHashMap::default(),
            context_epoch: next_context_epoch_base(),
            global_eval_programs: FxHashMap::default(),
            direct_eval_programs: FxHashMap::default(),
            strict_direct_eval_code: FxHashMap::default(),
            owned_scripts: Vec::new(),
            reclaim_passes: 0,
            unchecked_reclaimable: 0,
            settled_reclaimable_bytes: 0,
            no_entry_facts: Rc::default(),
            js_jit_tracked_functions: 0,
            js_jit_tracking_exhaustions: 0,
            js_jit_rejected_functions: 0,
            jit_code_cache: JitCodeCacheBudget::default(),
            wasm_module_compile: initial_wasm_module_compile(),
            js_jit_diagnostics: (crate::trace::Channel::JsJit.on()
                || crate::trace::Channel::Census.on())
            .then(FxHashMap::default),
            js_jit_lane_methods_enabled: tiers.stress,
            warming_ticks: std::cell::Cell::new(0),
            #[cfg(any(test, feature = "test-support"))]
            js_entry_specializations_enabled: true,
            js_jit_dataview_float64_get_entries: 0,
            js_jit_dataview_float64_set_entries: 0,
            tier_events: Default::default(),
            tiers,
        }
    }
}

impl ProgramStore {
    pub fn len(&self) -> usize {
        self.programs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.programs.is_empty()
    }

    #[inline(always)]
    fn entry(&self, id: ProgramId) -> Option<&ProgramEntry> {
        self.programs.get(id.index())?.as_deref()
    }

    /// Every mutation goes through here, so it also marks the program's roots pending.
    fn entry_mut(&mut self, id: ProgramId) -> Option<&mut ProgramEntry> {
        self.context_epoch += 1;
        let entry = self.programs.get_mut(id.index())?.as_deref_mut()?;
        entry.minor_root_traces = PromotionAge::OLDEST.minors();
        Some(entry)
    }
}

impl ProgramStore {
    /// Whether dropping the store reports something (`QUENCH_TRACE=js-jit`).
    pub fn reports_on_drop(&self) -> bool {
        self.js_jit_diagnostics.is_some()
    }
}

/// The diagnostics report's ratios are parts per million.
const PARTS_PER_MILLION: u128 = 1_000_000;

/// `part` of `whole` in parts per million, capped at the whole; zero of nothing is zero.
fn parts_per_million(part: u64, whole: u64) -> u64 {
    if whole == 0 {
        return 0;
    }
    (u128::from(part) * PARTS_PER_MILLION / u128::from(whole)).min(PARTS_PER_MILLION) as u64
}

impl Drop for ProgramStore {
    fn drop(&mut self) {
        crate::vm::layer_hooks::end_lane_run();
        let census = crate::trace::Channel::Census.on();
        if census && self.js_jit_diagnostics.is_some() {
            eprintln!("{}", self.tier_census().render());
        }
        if !census || crate::trace::Channel::JsJit.on() {
            self.report_js_jit();
        }
    }
}

fn write_json_string(output: &mut impl std::io::Write, value: &str) -> std::io::Result<()> {
    write!(output, "\"")?;
    for character in value.chars() {
        match character {
            '"' => write!(output, "\\\"")?,
            '\\' => write!(output, "\\\\")?,
            '\n' => write!(output, "\\n")?,
            '\r' => write!(output, "\\r")?,
            '\t' => write!(output, "\\t")?,
            character if character <= '\u{1f}' => write!(output, "\\u{:04x}", character as u32)?,
            character => write!(output, "{character}")?,
        }
    }
    write!(output, "\"")
}

fn numeric_promotion_decision(tiers: &Tiers, numeric: u8, observations: u8) -> Option<bool> {
    let minimum = tiers
        .js_function
        .promotion_looks
        .iter()
        .find_map(|(look, minimum)| (*look == observations).then_some(*minimum))?;
    Some(numeric >= minimum)
}

/// Count one view-less run of a function; true once its deferred runs are complete.
fn deferred_run_completes(runs: &std::cell::Cell<u8>) -> bool {
    let held = runs.get();
    if held & loops::DEFERRED_RUNS >= LANE_VIEW_DEFERRED_RUNS {
        return true;
    }
    runs.set(held + 1);
    false
}

/// A program's lane views by function, derived on first use (`ProgramStore::entry_lane_view`).

#[cfg(test)]
mod jit_code_cache_tests;

/// The slot `index` of a dense table, which grows to hold it. A table keyed by a program's own
/// function, site or program index is as long as the largest index it has recorded.
pub(super) fn grown_slot<T: Default>(table: &mut Vec<T>, index: usize) -> &mut T {
    if table.len() <= index {
        table.resize_with(index + 1, T::default);
    }
    &mut table[index]
}
