use crate::vm::EngineLaneView;
use crate::vm::tier_policy::{TierRows, Tiers};
use super::wtf16::JsString;
use crate::Value;
use crate::bytecode::ResidualProgram;
use std::rc::{Rc, Weak};
use crate::heap::{PromotionAge, WeakHandle};
use rustc_hash::FxHashMap;
use residual::{EncodedResidual, Residual};

/// The spacing of the context epochs each store starts from, so no two stores share one.
const CONTEXT_EPOCH_STRIDE: u64 = 1 << 40;

pub mod lane_publication;
mod chunks;
mod eval_cache;
mod js_jit_report;
mod loops;
mod residual;
mod root_constants;
mod snapshot;
mod tier_census;
mod wasm_tier;
pub(super) use wasm_tier::WasmTierState;

#[derive(Default)]
struct JsJitCounters {
    source_name: Option<Box<str>>,
    function_name: Option<Box<str>>,
    parameter_count: u16,
    instruction_count: u32,
    guard_conditional_branches: u32,
    guard_typeof_ops: u32,
    guard_strict_comparisons: u32,
    guard_relational_comparisons: u32,
    entries: u64,
    lane_entries: u64,
    numeric_entries: u64,
    promotions: u64,
    compile_attempts: u64,
    compile_successes: u64,
    rejection_reason: Option<&'static str>,
    compile_ns: u64,
    native_entries: u64,
    field_cache_probes: u64,
    field_cache_hits: u64,
    field_cache_sites: FxHashMap<u16, (u64, u64)>,
    field_store_cache_probes: u64,
    field_store_cache_hits: u64,
    field_return_candidate_entries: u64,
    field_return_fixed_this_entries: u64,
    field_return_fast_entries: u64,
    field_increment_candidate_entries: u64,
    field_increment_fixed_this_entries: u64,
    field_increment_fast_entries: u64,
    captured_store_fast_entries: u64,
    numeric_find_fast_entries: u64,
    fallback_entries: u64,
    interpreter_completions: u64,
    interpreter_inclusive_ns: u64,
    opcode_counts: Vec<(u16, u32)>,
    call_sites: Vec<JsJitCallSiteCounters>,
    code_bytes: usize,
}

#[derive(Default)]
struct JsJitCallSiteCounters {
    pc: u32,
    opcode: u16,
    attempts: u64,
    direct_target: Option<(u32, u32)>,
    direct_target_calls: u64,
    alternate_target_calls: u64,
    other_target_calls: u64,
    outcomes: [u64; JsJitCallOutcome::COUNT],
    sampled_calls: u64,
    sampled_call_ns: [u64; JsJitCallOutcome::COUNT],
}

#[cfg(feature = "native-execution")]
impl JsJitCallSiteCounters {
    /// Counts one call by where it went: the site's first direct target, a later call to it,
    /// a call to another direct target, or a target that is not a direct callee.
    fn note_target(&mut self, direct_target: Option<(u32, u32)>) {
        match direct_target {
            Some(target) => match self.direct_target {
                None => {
                    self.direct_target = Some(target);
                    self.direct_target_calls = self.direct_target_calls.saturating_add(1);
                }
                Some(first) if first == target => {
                    self.direct_target_calls = self.direct_target_calls.saturating_add(1);
                }
                Some(_) => {
                    self.alternate_target_calls = self.alternate_target_calls.saturating_add(1);
                }
            },
            None => {
                self.other_target_calls = self.other_target_calls.saturating_add(1);
            }
        }
    }
}

#[cfg(feature = "native-execution")]
const JS_JIT_CALL_DIAGNOSTIC_SAMPLE_INTERVAL: u64 = 256;

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum JsJitCallOutcome {
    Continue = 0,
    TailCall = 1,
    PushFrame = 2,
    Return = 3,
    Await = 4,
    Yield = 5,
    Error = 6,
}

impl JsJitCallOutcome {
    const COUNT: usize = Self::Error as usize + 1;

    const ALL: [Self; Self::COUNT] = [
        Self::Continue,
        Self::TailCall,
        Self::PushFrame,
        Self::Return,
        Self::Await,
        Self::Yield,
        Self::Error,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Continue => "continue",
            Self::TailCall => "tail_call",
            Self::PushFrame => "push_frame",
            Self::Return => "return",
            Self::Await => "await",
            Self::Yield => "yield",
            Self::Error => "error",
        }
    }
}

use crate::vm::tier_policy::{JS_JIT_MAX_FUNCTIONS, JS_JIT_MAX_MAPPED_BYTES, WASM_JIT_MAX_TIER_ROOTS, WASM_JIT_MODULE_CLOCK_INTERVAL, WASM_JIT_MAX_TIER_MAPPED_BYTES, WASM_JIT_MAX_BASELINE_MAPPED_BYTES, JIT_MAX_ARTIFACTS, JIT_MAX_MAPPED_BYTES, WASM_MODULE_MIN_COVERAGE, WASM_MODULE_WEIGHED_FUNCTIONS, LANE_VIEW_DEFERRED_RUNS};

mod js_jit_entry_records;
mod lane_views;
mod reclaim_store;
mod module_records;
mod script_identity;
mod wasm_signature_records;
mod wasm_tier_slots;
mod js_tier_state;
mod js_jit_call_sites;
mod regexp_literal_cache;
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
    pub(super) const ADAPTIVE: Self =
        Self { work: 4096, after: std::time::Duration::from_millis(20) };
    /// Never compile whole: hot roots only (`QUENCH_DEV=wasm-selective`, for A/B runs).
    const NEVER: Self = Self { work: u32::MAX, after: std::time::Duration::MAX };
    /// Compile at the first entry, as eager compilation does: a conformance run that
    /// exercises every module's compiled code, and tests of module-wide code.
    pub(super) const EAGER: Self = Self { work: 1, after: std::time::Duration::ZERO };

    fn due(self, work: u32, since_first: std::time::Duration) -> bool {
        work >= self.work || since_first >= self.after
    }
}

/// The least an artifact holds in the code zone.
const JIT_MIN_ARTIFACT_BYTES: usize = crate::vm::engine_types::CODE_GRANULE;

#[derive(Clone, Copy)]
enum JitArtifactKind {
    BaselineWasm,
    JsFunction,
    WasmTierRoot,
}

/// One VM-local executable-code budget for the JavaScript, Wasm tier and eager
/// compiled-program artifacts. Tier-kind limits and the JS and Wasm tiers' aggregate
/// capacity are admitted and accounted together here; eager module artifacts have their own
/// ceiling (`WASM_JIT_MAX_BASELINE_MAPPED_BYTES`).
#[derive(Default)]
struct JitCodeCacheBudget {
    /// The JavaScript and Wasm tier artifacts, which share `JIT_MAX_ARTIFACTS` and
    /// `JIT_MAX_MAPPED_BYTES`.
    artifacts: usize,
    mapped_bytes: usize,
    /// Eager Wasm module artifacts, bounded apart (`WASM_JIT_MAX_BASELINE_MAPPED_BYTES`).
    baseline_artifacts: usize,
    baseline_mapped_bytes: usize,
    js_functions: usize,
    js_mapped_bytes: usize,
    wasm_tier_roots: usize,
    wasm_tier_mapped_bytes: usize,
}

impl JitCodeCacheBudget {
    fn can_retain(&self, kind: JitArtifactKind, mapped_bytes: usize) -> bool {
        let (count, bytes, max_count, max_bytes) = match kind {
            JitArtifactKind::BaselineWasm => {
                return self.baseline_mapped_bytes.saturating_add(mapped_bytes)
                    <= WASM_JIT_MAX_BASELINE_MAPPED_BYTES;
            }
            JitArtifactKind::JsFunction => (
                self.js_functions,
                self.js_mapped_bytes,
                JS_JIT_MAX_FUNCTIONS,
                JS_JIT_MAX_MAPPED_BYTES,
            ),
            JitArtifactKind::WasmTierRoot => (
                self.wasm_tier_roots,
                self.wasm_tier_mapped_bytes,
                WASM_JIT_MAX_TIER_ROOTS,
                WASM_JIT_MAX_TIER_MAPPED_BYTES,
            ),
        };
        count < max_count
            && bytes.saturating_add(mapped_bytes) <= max_bytes
            && self.artifacts < JIT_MAX_ARTIFACTS
            && self.mapped_bytes.saturating_add(mapped_bytes) <= JIT_MAX_MAPPED_BYTES
    }

    fn retain(&mut self, kind: JitArtifactKind, mapped_bytes: usize) -> bool {
        if !self.can_retain(kind, mapped_bytes) {
            return false;
        }
        if matches!(kind, JitArtifactKind::BaselineWasm) {
            self.baseline_artifacts += 1;
            self.baseline_mapped_bytes += mapped_bytes;
            return true;
        }
        self.artifacts += 1;
        self.mapped_bytes += mapped_bytes;
        match kind {
            JitArtifactKind::BaselineWasm => {}
            JitArtifactKind::JsFunction => {
                self.js_functions += 1;
                self.js_mapped_bytes += mapped_bytes;
            }
            JitArtifactKind::WasmTierRoot => {
                self.wasm_tier_roots += 1;
                self.wasm_tier_mapped_bytes += mapped_bytes;
            }
        }
        true
    }

    fn release(&mut self, kind: JitArtifactKind, artifacts: usize, mapped_bytes: usize) {
        if matches!(kind, JitArtifactKind::BaselineWasm) {
            self.baseline_artifacts = self.baseline_artifacts.saturating_sub(artifacts);
            self.baseline_mapped_bytes = self.baseline_mapped_bytes.saturating_sub(mapped_bytes);
            return;
        }
        self.artifacts = self.artifacts.saturating_sub(artifacts);
        self.mapped_bytes = self.mapped_bytes.saturating_sub(mapped_bytes);
        match kind {
            JitArtifactKind::BaselineWasm => {}
            JitArtifactKind::JsFunction => {
                self.js_functions = self.js_functions.saturating_sub(artifacts);
                self.js_mapped_bytes = self.js_mapped_bytes.saturating_sub(mapped_bytes);
            }
            JitArtifactKind::WasmTierRoot => {
                self.wasm_tier_roots = self.wasm_tier_roots.saturating_sub(artifacts);
                self.wasm_tier_mapped_bytes = self
                    .wasm_tier_mapped_bytes
                    .saturating_sub(mapped_bytes);
            }
        }
    }
}

#[derive(Clone)]
pub enum JsTierState {
    Hot { observations: u8, numeric: u8 },
    /// The numeric profile passed its look, so wait for a numeric entry before
    /// compiling the specialized artifact.
    PromotionPending,
    Rejected {
        entries: u64,
        reason: &'static str,
    },
    /// Terminal: no tier compiles the function again. Its rejections are deterministic (the same
    /// bytecode lowers to the same code), so a retry only repeats the compile.
    Unsupported,
    Compiled(Rc<crate::vm::engine_types::CompiledJsFunction>),
}

/// What one entry of a function does past counting it: whether it promotes the function's
/// tier state (a diagnostic event) and whether it compiles the function now. All four occur:
/// a pending numeric promotion compiles at a later numeric entry without promoting again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JsEntryStep {
    Count,
    Promote,
    Compile,
    PromoteAndCompile,
}

impl JsEntryStep {
    fn promotes(self) -> bool {
        matches!(self, Self::Promote | Self::PromoteAndCompile)
    }

    fn compiles(self) -> bool {
        matches!(self, Self::Compile | Self::PromoteAndCompile)
    }
}

/// One sparse tier-state table per program. Frontend-specific transitions and
/// artifacts stay typed, while JS and Wasm share the same state owner and
/// avoid carrying a second empty hash-map header in every program entry.
#[derive(Default)]
enum JitTierManager {
    #[default]
    Empty,
    JavaScript(FxHashMap<u32, JsTierState>),
    Wasm(WasmTiers),
}

/// A Wasm program's tier state: its functions' hotness and selective artifacts, and the
/// module-wide lifecycle that ends selective tiering.
#[derive(Default)]
struct WasmTiers {
    functions: FxHashMap<u32, WasmTierState>,
    /// The root whose selective artifact holds each function one holds: a function's own,
    /// else the first installed. A call finds its code without visiting every artifact.
    holders: FxHashMap<u32, u32>,
    module: WasmModuleTier,
}

impl WasmTiers {
    /// Keeps `root`'s selective artifact, the holder of each function it holds that none held.
    fn install(&mut self, root: u32, compiled: Rc<crate::vm::engine_types::CompiledProgram>) {
        for function in compiled.held_functions() { self.holders.entry(function as u32).or_insert(root); }
        self.holders.insert(root, root);
        *self.functions.entry(root).or_default() = WasmTierState::Compiled(compiled);
    }
}

/// A Wasm module's lifecycle under `--jit`. It starts with no eager artifact, so a short use
/// pays for the few functions it runs hot; once `WasmModuleCompile` says it runs long, the
/// whole module compiles at once, as eager tiering would have from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WasmModuleTier {
    /// The work observed so far: entries from the VM (interpreted calls, and host calls into
    /// the module), and interpreted loop work as entries (`TIERS.wasm.backedges_per_entry`);
    /// and when the first came.
    Selective { work: u32, first: Option<std::time::Instant> },
    /// The whole-module compile was claimed, eagerly or by escalation; its result is the
    /// program's `compiled`.
    Whole,
    /// The whole-module compile held code for less than `WASM_MODULE_MIN_COVERAGE` of the
    /// module's bytecodes: the module runs interpreted for good, its calls pay no tier
    /// lookups and its functions compile no roots (K-TIER T4a).
    Declined,
}

impl Default for WasmModuleTier {
    fn default() -> Self {
        Self::Selective { work: 0, first: None }
    }
}

impl JitTierManager {
    /// Apply JavaScript's bounded statistical promotion transition to the
    /// manager-owned tier record. ProgramStore handles only global counters
    /// and diagnostic side effects after this decision is complete.
    fn note_js_entry(
        &mut self,
        tiers: &Tiers,
        function: u32,
        numeric: bool,
        first_entry_candidate: bool,
        compiled_functions: usize,
        can_track: bool,
    ) -> JsEntryStep {
        if self.is_wasm() {
            return JsEntryStep::Count;
        }
        let full = compiled_functions >= JS_JIT_MAX_FUNCTIONS;
        let Some(state) = self.js_mut(function) else {
            if !can_track {
                return JsEntryStep::Count;
            }
            let (initial, step) = if full {
                (JsTierState::Unsupported, JsEntryStep::Count)
            } else if first_entry_candidate {
                (JsTierState::PromotionPending, JsEntryStep::PromoteAndCompile)
            } else {
                (JsTierState::Hot { observations: 1, numeric: u8::from(numeric) }, JsEntryStep::Count)
            };
            let inserted = self.js_insert(function, initial);
            debug_assert!(inserted);
            return step;
        };
        match state {
            JsTierState::Hot { observations, numeric: numeric_entries } => {
                *observations = observations.saturating_add(1);
                *numeric_entries = numeric_entries.saturating_add(u8::from(numeric));
                let promotion = numeric_promotion_decision(tiers, *numeric_entries, *observations);
                let (next, step) = if full {
                    (Some(JsTierState::Unsupported), JsEntryStep::Count)
                } else if first_entry_candidate || (promotion == Some(true) && numeric) {
                    (None, JsEntryStep::PromoteAndCompile)
                } else if promotion == Some(true) {
                    (Some(JsTierState::PromotionPending), JsEntryStep::Promote)
                } else {
                    let exhausted = promotion == Some(false) && *observations == u8::MAX;
                    (exhausted.then_some(JsTierState::Unsupported), JsEntryStep::Count)
                };
                if let Some(next) = next {
                    *state = next;
                }
                step
            }
            JsTierState::PromotionPending if full => {
                *state = JsTierState::Unsupported;
                JsEntryStep::Count
            }
            JsTierState::PromotionPending if numeric => JsEntryStep::Compile,
            JsTierState::PromotionPending
            | JsTierState::Rejected { .. }
            | JsTierState::Unsupported
            | JsTierState::Compiled(_) => JsEntryStep::Count,
        }
    }

    /// Advance the Wasm call-hotness state. Both the lane handoff and the
    /// ordinary dispatcher call this transition owner, so the threshold and
    /// one-shot attempt bit have one implementation.
    fn note_wasm_entry(&mut self, tiers: &Tiers, function: u32, lane_handoff: bool) -> bool {
        let Some(state) = self.wasm_mut_or_default(function) else {
            return false;
        };
        let WasmTierState::Counting(count) = *state else {
            return false;
        };
        let count = count.saturating_add(1);
        if lane_handoff && count >= tiers.wasm.promotion_entries {
            return true;
        }
        if count < tiers.wasm.promotion_entries {
            *state = WasmTierState::Counting(count);
            return false;
        }
        *state = WasmTierState::Attempted;
        true
    }

    /// `note_wasm_tier_backedges`'s transition: one more observation, held below the
    /// threshold.
    fn note_wasm_backedges(&mut self, tiers: &Tiers, function: u32) {
        let Some(state) = self.wasm_mut_or_default(function) else {
            return;
        };
        if let WasmTierState::Counting(count) = state {
            *count = count.saturating_add(1).min(tiers.wasm.promotion_entries - 1);
        }
    }

    fn js(&self, function: u32) -> Option<&JsTierState> {
        match self {
            Self::JavaScript(functions) => functions.get(&function),
            Self::Empty | Self::Wasm(_) => None,
        }
    }

    fn js_mut(&mut self, function: u32) -> Option<&mut JsTierState> {
        match self {
            Self::JavaScript(functions) => functions.get_mut(&function),
            Self::Empty | Self::Wasm(_) => None,
        }
    }

    fn js_insert(&mut self, function: u32, state: JsTierState) -> bool {
        if matches!(self, Self::Empty) {
            *self = Self::JavaScript(FxHashMap::default());
        }
        match self {
            Self::JavaScript(functions) => {
                if let std::collections::hash_map::Entry::Vacant(slot) = functions.entry(function) {
                    slot.insert(state);
                    true
                } else {
                    false
                }
            }
            Self::Empty | Self::Wasm(_) => false,
        }
    }

    fn js_values(&self) -> impl Iterator<Item = &JsTierState> {
        let functions = match self {
            Self::JavaScript(functions) => Some(functions),
            Self::Empty | Self::Wasm(_) => None,
        };
        functions.into_iter().flat_map(|functions| functions.values())
    }

    fn wasm(&self, function: u32) -> Option<&WasmTierState> {
        match self {
            Self::Wasm(tiers) => tiers.functions.get(&function),
            Self::Empty | Self::JavaScript(_) => None,
        }
    }

    fn wasm_mut_or_default(&mut self, function: u32) -> Option<&mut WasmTierState> {
        if matches!(self, Self::Empty) {
            *self = Self::Wasm(WasmTiers::default());
        }
        match self {
            Self::Wasm(tiers) => Some(tiers.functions.entry(function).or_default()),
            Self::Empty | Self::JavaScript(_) => None,
        }
    }

    /// The selective artifact holding `function` (`WasmTiers::holders`).
    fn wasm_holding(&self, function: u32) -> Option<&Rc<crate::vm::engine_types::CompiledProgram>> {
        let Self::Wasm(tiers) = self else { return None };
        tiers.functions.get(tiers.holders.get(&function)?)?.compiled()
    }

    fn wasm_values(&self) -> impl Iterator<Item = &WasmTierState> {
        let functions = match self {
            Self::Wasm(tiers) => Some(&tiers.functions),
            Self::Empty | Self::JavaScript(_) => None,
        };
        functions.into_iter().flat_map(|functions| functions.values())
    }

    fn wasm_tiers_mut(&mut self) -> Option<&mut WasmTiers> {
        if matches!(self, Self::Empty) {
            *self = Self::Wasm(WasmTiers::default());
        }
        match self {
            Self::Wasm(tiers) => Some(tiers),
            Self::Empty | Self::JavaScript(_) => None,
        }
    }

    /// Count `work` more entries of a selective module; whether `policy` says its
    /// whole-module compile is due (claimed by `claim_wasm_module_escalation`).
    fn note_wasm_module_work(&mut self, work: u32, policy: WasmModuleCompile) -> bool {
        match self.wasm_tiers_mut().map(|tiers| &mut tiers.module) {
            Some(WasmModuleTier::Selective { work: observed, first }) => {
                let first = *first.get_or_insert_with(std::time::Instant::now);
                let before = *observed;
                *observed = observed.saturating_add(work);
                // A passed time bound counts as the work bound from then on, so every later
                // entry, whichever path observes it, finds the compile due.
                if *observed / WASM_JIT_MODULE_CLOCK_INTERVAL != before / WASM_JIT_MODULE_CLOCK_INTERVAL
                    && policy.due(0, first.elapsed())
                {
                    *observed = (*observed).max(policy.work);
                }
                policy.due(*observed, std::time::Duration::ZERO)
            }
            Some(WasmModuleTier::Whole | WasmModuleTier::Declined) | None => false,
        }
    }

    /// Whether the module's hot functions compile one by one (`WasmTierState`): under the
    /// selective A/B arm, which never compiles a module whole, or once a module's whole
    /// compile was claimed without an artifact (it failed, or the budget refused it). A module
    /// still waiting to compile whole runs interpreted until then: a short use (an npm
    /// package's one source-map parse) runs faster in the interpreter than through root
    /// compiles, and a long one would throw them away at its whole compile.
    fn wasm_promotes_roots(&self, policy: WasmModuleCompile) -> bool {
        !self.wasm_module_declined() && (policy == WasmModuleCompile::NEVER || !self.wasm_module_selective())
    }

    fn wasm_module_declined(&self) -> bool {
        matches!(self, Self::Wasm(tiers) if tiers.module == WasmModuleTier::Declined)
    }

    fn wasm_module_selective(&self) -> bool {
        match self {
            Self::Wasm(tiers) => matches!(tiers.module, WasmModuleTier::Selective { .. }),
            Self::Empty => true,
            Self::JavaScript(_) => false,
        }
    }

    /// Claim the one whole-module compile of a selective module (`note_wasm_module_work`
    /// said it is due), and retire its selective artifacts: the module artifact holds every
    /// function they hold. Returns the retired artifacts' mapped bytes, or `None` when the
    /// module is not selective.
    fn claim_wasm_module_escalation(&mut self) -> Option<(usize, usize)> {
        let tiers = match self {
            Self::Wasm(tiers) => tiers,
            Self::Empty | Self::JavaScript(_) => return None,
        };
        if matches!(tiers.module, WasmModuleTier::Whole | WasmModuleTier::Declined) {
            return None;
        }
        tiers.module = WasmModuleTier::Whole;
        tiers.holders.clear();
        let retired = tiers
            .functions
            .values_mut()
            .filter_map(WasmTierState::take_compiled)
            .fold((0, 0), |(count, bytes), compiled| (count + 1, bytes + compiled.mapped_bytes()));
        Some(retired)
    }

    fn is_javascript(&self) -> bool {
        matches!(self, Self::JavaScript(_))
    }

    fn is_wasm(&self) -> bool {
        matches!(self, Self::Wasm(_))
    }
}

/// The one object a callee-argument RegExp literal site shares (`Vm::regexp_literal_argument_of`),
/// and what keeps it unobservable: it is answered again only in `frame`, the frame of the
/// evaluation that made it (`lane_allocations::regexp_argument_key`), while the current realm is
/// `realm`, `watch` (on the values of `RegExp.prototype`) is published and the `@@species` fuse of
/// `constructor` holds.
pub(crate) struct RegExpArgumentShare {
    pub(crate) object: Value,
    pub(crate) frame: usize,
    pub(crate) realm: Value,
    pub(crate) constructor: Value,
    pub(crate) watch: crate::heap::PrototypeValueWatch,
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
    /// The source texts `Function.prototype.toString` made, by function: few functions are
    /// printed, so the table holds those alone, not a slot for each function and its room.
    function_sources: FxHashMap<u32, Value>,
    /// Each RegExp literal site's record, shared by every object it evaluates to.
    regexp_literals: Vec<Option<Rc<crate::heap::RegExpMeta>>>,
    /// The one object each receiver-only literal site evaluates to while it cannot escape
    /// (`RegExpLiteralSite::receiver`, `Vm::regexp_literal_receiver`).
    regexp_receivers: FxHashMap<u32, Value>,
    /// The one object each callee-argument literal site shares while it cannot escape
    /// (`Vm::regexp_literal_argument_of`).
    regexp_arguments: FxHashMap<u32, RegExpArgumentShare>,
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
    raw_masks: std::cell::RefCell<FxHashMap<u32, Option<Rc<crate::compile::liveness::RegisterMasks>>>>,
    /// Per function: what the JavaScript tier found at its entries (`js_entry_facts`).
    js_entry_facts: JsEntryFactsTable,
    /// Per function: the runs it has made without its lane view (`entry_lane_view`,
    /// `call_may_derive_in_lane`), up to `LANE_VIEW_DEFERRED_RUNS`.
    lane_deferred: Vec<std::cell::Cell<u8>>,
    /// The program's compiled functions, once the compiled mode first calls
    /// one; `Some(None)` records that none compile.
    compiled: Option<Option<Rc<crate::vm::engine_types::CompiledProgram>>>,
    /// Sparse frontend-specific hotness state and compiled artifacts, owned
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

pub struct ProgramStore {
    /// Weak native-call proofs: the published bodies that call callees, whose publications root those callees.
    native_call_bindings: std::cell::RefCell<Vec<lane_publication::NativeCallBinding>>,
    /// The bodies published by what they compile from (`lane_publication::LaneKey`).
    /// The compiles each body or loop entry has had (`lane_publication::LaneKey`'s first three).
    lane_compiles: std::cell::RefCell<std::collections::BTreeMap<(u32, u32, Option<u32>), u8>>,
    /// The IR size of the last lane plan from each entry of each function (`Vm::start_lane_method`):
    /// what deciding the next compile's worth from costs, before planning it again.
    lane_plan_ir: std::cell::RefCell<std::collections::BTreeMap<(u32, u32, Option<u32>), usize>>,
    lane_installed: std::cell::RefCell<std::collections::BTreeMap<lane_publication::LaneKey, Weak<crate::vm::engine_types::PublishedLaneMethod>>>,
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
    owned_scripts: FxHashMap<ProgramId, OwnedScript>,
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
            owned_scripts: FxHashMap::default(),
            reclaim_passes: 0,
            unchecked_reclaimable: 0,
            settled_reclaimable_bytes: 0,
            no_entry_facts: Rc::default(),
            js_jit_tracked_functions: 0,
            js_jit_tracking_exhaustions: 0,
            js_jit_rejected_functions: 0,
            jit_code_cache: JitCodeCacheBudget::default(),
            wasm_module_compile: initial_wasm_module_compile(),
            js_jit_diagnostics: (crate::trace::Channel::JsJit.on() || crate::trace::Channel::Census.on()).then(FxHashMap::default),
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
            character if character <= '\u{1f}' => {
                write!(output, "\\u{:04x}", character as u32)?
            }
            character => write!(output, "{character}")?,
        }
    }
    write!(output, "\"")
}

fn numeric_promotion_decision(tiers: &Tiers, numeric: u8, observations: u8) -> Option<bool> {
    let minimum = tiers.js_function.promotion_looks
        .iter()
        .find_map(|(look, minimum)| (*look == observations).then_some(*minimum))?;
    Some(numeric >= minimum)
}

/// The label the `profile-lane-exits` function census gives `function` of `entry`'s program.
#[cfg(feature = "profile-lane-exits")]
fn census_label(entry: &ProgramEntry, function: u32) -> String {
    let code = &entry.residual;
    let body = code.function_get(function as usize);
    format!(
        "{} f{function} {} @{:?}",
        code.source_name,
        body.and_then(|body| body.name).map(|atom| code.atoms[atom as usize].to_string()).unwrap_or_default(),
        body.and_then(|body| body.source_span).map(|span| span.start),
    )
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
/// The table itself is made on the program's first lane use: most programs a process restores
/// or loads never enter the lane, and a table zeroed for each of their functions cost a
/// restored process about 54 fresh pages (2,493 functions at 88 bytes). Its cells point into
/// `arena`, which holds the derived views in derivation order, so the table costs a pointer
/// per function: most functions never run (fastify's JSON route over HTTP, memory-first,
/// 2026-10-25: about 12,800 functions in its programs, whose 88-byte cells were 1.1 MB at
/// the peak).
#[derive(Default)]
pub(super) struct LaneViews {
    table: std::cell::OnceCell<LaneViewTable>,
    /// The derived views in chunks that never grow past their capacity, so a view's address is
    /// fixed while its program holds it. Each chunk holds as many as all earlier chunks together
    /// (`LANE_VIEW_FIRST_CHUNK` first), so a program's views take a few allocations with at
    /// most half of the arena unused, and lie together in the order the program derived them.
    arena: std::cell::RefCell<Vec<Vec<crate::vm::engine_types::LaneView>>>,
}

/// The views a program's first arena chunk holds: most programs that enter the lane derive
/// a handful of views, which this keeps in one allocation of 704 bytes.
const LANE_VIEW_FIRST_CHUNK: usize = 8;

/// A program's lane view cells, one per function slot its table can reach. A large table lies
/// on fresh zero pages, an empty cell being zero bits, so only the pages of functions that
/// derive a view become resident: each eval of first-inspector-code-load builds a program of
/// 31K functions whose top level alone derives a view, and kept a 250 KB table written whole.
enum LaneViewTable {
    Boxed(Box<[LaneViewCell]>),
    Mapped { base: std::ptr::NonNull<LaneViewCell>, len: usize, bytes: usize },
}

/// The smallest table that takes its own mapping, which costs two system calls.
const MAPPED_LANE_VIEW_TABLE_BYTES: usize = 4 * super::site_table::MAPPING_GRANULE_BYTES;

// An empty cell is zero bits, which a fresh mapping holds.
const _: () = assert!(
    // SAFETY: a cell is one pointer-sized `Option<NonNull>`, whose `None` this reads.
    unsafe { std::mem::transmute::<LaneViewCell, usize>(std::cell::OnceCell::new()) } == 0
);

impl LaneViewTable {
    fn new(len: usize) -> Self {
        let bytes = len * size_of::<LaneViewCell>();
        if bytes < MAPPED_LANE_VIEW_TABLE_BYTES {
            return Self::Boxed((0..len).map(|_| std::cell::OnceCell::new()).collect());
        }
        let bytes = bytes.next_multiple_of(super::site_table::MAPPING_GRANULE_BYTES);
        let base = super::site_table::storage::map_zeroed(bytes).cast();
        Self::Mapped { base, len, bytes }
    }
}

impl std::ops::Deref for LaneViewTable {
    type Target = [LaneViewCell];

    #[inline(always)]
    fn deref(&self) -> &[LaneViewCell] {
        match self {
            Self::Boxed(cells) => cells,
            // SAFETY: the mapping holds `len` cells, zero bits being empty ones, for the table's
            // life.
            Self::Mapped { base, len, .. } => unsafe { std::slice::from_raw_parts(base.as_ptr(), *len) },
        }
    }
}

impl Drop for LaneViewTable {
    fn drop(&mut self) {
        if let Self::Mapped { base, bytes, .. } = *self {
            // SAFETY: the mapping came from `map_zeroed` with these bytes, and the table is its
            // only reader.
            unsafe { super::site_table::storage::unmap(base.cast(), bytes) };
        }
    }
}

/// One function's derived lane view, in its program's arena (`LaneViews::arena`).
pub(super) type LaneViewCell = std::cell::OnceCell<std::ptr::NonNull<crate::vm::engine_types::LaneView>>;

/// The view a cell holds, if its function's was derived.
#[inline(always)] pub fn derived_lane_view(cell: &LaneViewCell) -> Option<&crate::vm::engine_types::LaneView> {
    // SAFETY: a cell points into its table's arena (`LaneViews::store`), which outlives it.
    cell.get().map(|view| unsafe { view.as_ref() })
}

/// `function`'s view in its cell `view`, which `derive` makes from `code` if it has none yet.
fn store_lane_view<'s>(
    entry: &'s ProgramEntry,
    function: u32,
    code: &crate::bytecode::Function,
    view: &LaneViewCell,
    derive: impl FnOnce(
        &crate::bytecode::Function,
        &[Value],
        crate::bytecode::ProgramKind,
        &dyn Fn() -> Option<&'s std::rc::Rc<crate::compile::liveness::RegisterMasks>>,
        &[crate::bytecode::FieldSite],
    ) -> crate::vm::engine_types::LaneView,
) -> *const crate::vm::engine_types::LaneView {
    view.get_or_init(|| {
        // Only a loop tier reads the masks; a collection derives them otherwise.
        let live = || entry.residual.shared_register_root_masks(function);
        entry.residual.pin_tier0(function as usize);
        let view = derive(code, &entry.constants, entry.residual.kind, &live, &entry.residual.field_sites);
        #[cfg(feature = "profile-lane-exits")]
        {
            let (start, end) = view.record_range();
            super::lane_exits::register_view(start, end, census_label(entry, function), code.instructions().map(|instruction| instruction.op()).collect());
        }
        entry.views_in_lane.store(view)
    })
    .as_ptr()
}

impl LaneViews {
    /// Notifies every derived view that shape compaction invalidated its bindings.
    fn invalidate_shape_bindings(&self) {
        for view in self.arena.borrow().iter().flatten() {
            view.invalidate_shape_bindings();
        }
    }

    /// The table, one cell per function of `residual`. Its address is fixed once made, as
    /// the lane context's pointer to it requires.
    #[inline(always)]
    fn of(&self, residual: &ResidualProgram) -> &[LaneViewCell] {
        self.table.get().map_or_else(|| self.make_table(residual), |table| table)
    }

    #[cold]
    fn make_table(&self, residual: &ResidualProgram) -> &[LaneViewCell] {
        self.table.get_or_init(|| LaneViewTable::new(residual.functions.capacity()))
    }

    /// `function`'s view if it has one, without making the table.
    fn derived(&self, function: u32) -> Option<&crate::vm::engine_types::LaneView> {
        derived_lane_view(self.table.get()?.get(function as usize)?)
    }

    /// `view` moved into the arena, at an address fixed while the arena holds it.
    fn store(&self, view: crate::vm::engine_types::LaneView) -> std::ptr::NonNull<crate::vm::engine_types::LaneView> {
        let mut arena = self.arena.borrow_mut();
        if arena.last().is_none_or(|chunk| chunk.len() == chunk.capacity()) {
            let held: usize = arena.iter().map(Vec::len).sum();
            arena.push(Vec::with_capacity(held.max(LANE_VIEW_FIRST_CHUNK)));
        }
        let chunk = arena.last_mut().expect("the arena has a chunk with room");
        chunk.push(view);
        let stored = std::ptr::NonNull::from(chunk.last().expect("the view just stored"));
        stored
    }
}

// Profiled builds deliberately disable JS function tiers (`Vm::tier_may_run`).
#[cfg(all(test, not(quench_profiled)))]
mod lane_diagnostic_tests {
    #[test]
    fn plain_lane_calls_remain_visible_after_numeric_tier_rejection() {
        let program = crate::Engine::compile(crate::ExecutionRequest::script(
            r#"
                function label(value) { return value + '!'; }
                function drive(count) {
                    let result;
                    for (let index = 0; index < count; index++) result = label(index);
                    return result;
                }
                for (let round = 0; round < 4; round++) {
                    if (drive(2000) !== '1999!') throw Error('lane call result');
                }
            "#,
            "lane-diagnostic-entries.js",
        )).unwrap();
        let mut vm = crate::vm::Vm::new(crate::test_host::TestHost::default());
        vm.set_execution_mode(crate::ExecutionMode::Compiled);
        vm.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        let counters = vm.programs.js_jit_diagnostics.as_ref().unwrap().values()
            .find(|counters| counters.function_name.as_deref() == Some("label"))
            .expect("the called function must have diagnostic counters");
        assert!(counters.lane_entries > 1000,
            "hot plain calls must stay visible after tier rejection: {} tier entries, {} lane entries",
            counters.entries, counters.lane_entries);
    }
}

#[cfg(test)]
mod jit_code_cache_tests {
    use crate::vm::tier_policy::TierRows;
    use super::{
        JIT_MAX_ARTIFACTS, JIT_MAX_MAPPED_BYTES, JS_JIT_MAX_FUNCTIONS, WASM_JIT_MAX_BASELINE_MAPPED_BYTES,
        JS_JIT_MAX_MAPPED_BYTES, JitArtifactKind, JitCodeCacheBudget,
        WASM_JIT_MAX_TIER_MAPPED_BYTES, WASM_JIT_MAX_TIER_ROOTS,
    };

    #[test]
    fn wasm_module_compiles_whole_once_its_work_or_time_says_it_runs_long() {
        use super::WasmModuleCompile as Policy;
        let policy = Policy::ADAPTIVE;
        assert!(!policy.due(1, std::time::Duration::ZERO));
        assert!(!policy.due(policy.work - 1, policy.after / 2));
        assert!(policy.due(policy.work, std::time::Duration::ZERO));
        assert!(policy.due(1, policy.after));
        assert!(Policy::EAGER.due(1, std::time::Duration::ZERO));
        assert!(!Policy::NEVER.due(u32::MAX - 1, std::time::Duration::MAX / 2));
    }

    #[test]
    fn shared_jit_cache_budget_tracks_mixed_artifacts() {
        let mut cache = JitCodeCacheBudget::default();
        assert!(cache.retain(JitArtifactKind::JsFunction, 128 * 1024));
        assert!(cache.retain(JitArtifactKind::WasmTierRoot, 256 * 1024));
        assert_eq!(cache.artifacts, 2);
        assert_eq!(cache.mapped_bytes, 384 * 1024);

        cache.release(JitArtifactKind::WasmTierRoot, 1, 256 * 1024);
        assert_eq!(cache.artifacts, 1);
        assert_eq!(cache.mapped_bytes, 128 * 1024);

        // An eager module artifact larger than the shared ceiling is admitted against its
        // own, and leaves the tiers' allowance as it was.
        assert!(cache.retain(JitArtifactKind::BaselineWasm, JIT_MAX_MAPPED_BYTES + 1));
        assert_eq!((cache.artifacts, cache.mapped_bytes), (1, 128 * 1024));
        assert!(cache.can_retain(JitArtifactKind::JsFunction, 128 * 1024));
        assert!(!cache.can_retain(
            JitArtifactKind::BaselineWasm,
            WASM_JIT_MAX_BASELINE_MAPPED_BYTES - JIT_MAX_MAPPED_BYTES
        ));
        cache.release(JitArtifactKind::BaselineWasm, 1, JIT_MAX_MAPPED_BYTES + 1);
        assert!(cache.can_retain(JitArtifactKind::BaselineWasm, WASM_JIT_MAX_BASELINE_MAPPED_BYTES));
    }

    #[test]
    fn shared_jit_cache_enforces_each_tier_limit() {
        let mut cache = JitCodeCacheBudget::default();
        for _ in 0..JS_JIT_MAX_FUNCTIONS {
            assert!(cache.retain(JitArtifactKind::JsFunction, 0));
        }
        assert!(!cache.can_retain(JitArtifactKind::JsFunction, 0));
        assert!(!cache.can_retain(JitArtifactKind::JsFunction, JS_JIT_MAX_MAPPED_BYTES + 1));

        for _ in 0..WASM_JIT_MAX_TIER_ROOTS {
            assert!(cache.retain(JitArtifactKind::WasmTierRoot, 0));
        }
        assert!(!cache.can_retain(JitArtifactKind::WasmTierRoot, 0));
        assert!(!cache.can_retain(
            JitArtifactKind::WasmTierRoot,
            WASM_JIT_MAX_TIER_MAPPED_BYTES + 1
        ));
        assert_eq!(cache.artifacts, JIT_MAX_ARTIFACTS);
        // Full tiers do not hold back an eager module artifact.
        assert!(cache.can_retain(JitArtifactKind::BaselineWasm, 0));
    }

    #[test]
    fn jit_tier_manager_rejects_cross_frontend_state_for_one_program() {
        let mut tiers = super::JitTierManager::default();
        assert!(tiers.js_insert(3, super::JsTierState::Unsupported));
        assert!(tiers.wasm_mut_or_default(3).is_none());
        assert!(tiers.wasm_mut_or_default(4).is_none());
        assert!(matches!(tiers.js(3), Some(super::JsTierState::Unsupported)));
        assert_eq!(tiers.js_values().count(), 1);
        assert_eq!(tiers.wasm_values().count(), 0);

        let mut wasm_tiers = super::JitTierManager::default();
        assert!(wasm_tiers.wasm_mut_or_default(4).is_some());
        assert!(!wasm_tiers.js_insert(3, super::JsTierState::Unsupported));
        assert_eq!(wasm_tiers.wasm_values().count(), 1);
        assert_eq!(
            wasm_tiers.note_js_entry(TierRows::Measured.table(), 3, true, true, 0, true),
            super::JsEntryStep::Count
        );
    }

    #[test]
    fn jit_tier_manager_owns_frontend_promotion_transitions() {
        let mut js_tiers = super::JitTierManager::default();
        let first = js_tiers.note_js_entry(TierRows::Measured.table(), 1, true, true, 0, true);
        assert_eq!(first, super::JsEntryStep::PromoteAndCompile);
        assert!(matches!(
            js_tiers.js(1),
            Some(super::JsTierState::PromotionPending)
        ));

        let mut wasm_tiers = super::JitTierManager::default();
        for _ in 1..TierRows::Measured.table().wasm.promotion_entries {
            assert!(!wasm_tiers.note_wasm_entry(TierRows::Measured.table(), 2, false));
        }
        assert!(wasm_tiers.note_wasm_entry(TierRows::Measured.table(), 2, false));
        assert!(!wasm_tiers.note_wasm_entry(TierRows::Measured.table(), 2, false));
        assert!(matches!(
            wasm_tiers.wasm(2),
            Some(super::WasmTierState::Attempted)
        ));
    }
}

/// A program's `JsEntryFacts` by function, the table made on the tier's first entry of one.
#[derive(Default)]
pub(super) struct JsEntryFactsTable(
    std::cell::OnceCell<Box<[std::cell::OnceCell<Rc<crate::vm::engine_types::JsEntryFacts>>]>>,
);

// An empty cell is zero bits, which the zeroed table relies on.
const _: () = assert!(
    // SAFETY: a cell is one pointer-sized `Option<Rc<_>>`, whose `None` this reads.
    unsafe { std::mem::transmute::<std::cell::OnceCell<Rc<crate::vm::engine_types::JsEntryFacts>>, usize>(std::cell::OnceCell::new()) } == 0
);

/// `len` empty entry-fact cells on zero pages: a program's table takes a cell for each function
/// it may append, and a filled table would touch every page of them at the first JavaScript
/// tier entry of any function. Only the pages of functions that enter the tier become resident.
fn zeroed_entry_facts(len: usize) -> Box<[std::cell::OnceCell<Rc<crate::vm::engine_types::JsEntryFacts>>]> {
    let zeros: Box<[usize]> = vec![0; len].into_boxed_slice();
    let cells = Box::into_raw(zeros) as *mut [std::cell::OnceCell<Rc<crate::vm::engine_types::JsEntryFacts>>];
    // SAFETY: the allocation is `len` words, the layout of `len` cells of one pointer each
    // (asserted above), zeroed, so every cell is empty; the box alone owns it.
    unsafe { Box::from_raw(cells) }
}

/// Counts a comparison in the guard census: strict (in)equality in its third column, an
/// order (`<`, `<=`, `>`, `>=`) in its fourth.
fn count_comparison_guard(census: &mut (u32, u32, u32, u32), operator: u32) {
    use oxc_ast::ast::BinaryOperator;
    const STRICT: [BinaryOperator; 2] = [BinaryOperator::StrictEquality, BinaryOperator::StrictInequality];
    const ORDER: [BinaryOperator; 4] = [
        BinaryOperator::LessThan,
        BinaryOperator::LessEqualThan,
        BinaryOperator::GreaterThan,
        BinaryOperator::GreaterEqualThan,
    ];
    let named = |operators: &[BinaryOperator]| operators.iter().any(|&named| named as u32 == operator);
    if named(&STRICT) {
        census.2 = census.2.saturating_add(1);
    } else if named(&ORDER) {
        census.3 = census.3.saturating_add(1);
    }
}

/// `len` zero counts on zero pages: a program's per-function counts take a slot for each
/// function it may append, which a filled table would touch at its load.
pub(super) fn zeroed_counts(len: usize) -> Vec<std::cell::Cell<u8>> {
    let mut zeros = std::mem::ManuallyDrop::new(vec![0u8; len]);
    // SAFETY: `Cell<u8>` has the layout of `u8`, so the zeroed buffer is `len` counts of 0,
    // owned by the new vector alone.
    unsafe { Vec::from_raw_parts(zeros.as_mut_ptr().cast::<std::cell::Cell<u8>>(), zeros.len(), zeros.capacity()) }
}

/// The tiers of a Wasm entry made where no compile is (`wasm_activation::offer_entry`): the lane's.
/// They count the entry as the general loop's tiers do, and hand a compile it makes due to the
/// general loop, which makes it at the same call (`Compile::Leave`).
pub struct HandoffTiers<'a> {
    pub store: &'a mut ProgramStore,
    pub program: ProgramId,
}

impl crate::staged::wasm_activation::WasmEntryTiers for HandoffTiers<'_> {
    type Code = Rc<crate::vm::engine_types::CompiledProgram>;

    #[inline(always)]
    fn whole(&mut self, function: u32) -> Option<Self::Code> {
        self.store.compiled(self.program).flatten().filter(|compiled| compiled.has_function(function as usize))
    }

    #[inline(always)]
    fn note_module_work(&mut self) -> bool {
        self.store.note_wasm_module_entry(self.program)
    }

    fn compile_whole(&mut self) -> crate::staged::wasm_activation::Compile {
        crate::staged::wasm_activation::Compile::Leave
    }

    #[inline(always)]
    fn root(&mut self, function: u32) -> Option<Self::Code> {
        self.store.wasm_tier_containing(self.program, function)
    }

    #[inline(always)]
    fn root_admissible(&mut self, function: u32) -> bool {
        self.store.wasm_root_admissible(self.program, function)
    }

    #[inline(always)]
    fn note_root_entry(&mut self, function: u32) -> bool {
        self.store.note_wasm_root_entry(self.program, function, true)
    }

    fn compile_root(&mut self, _function: u32) -> crate::staged::wasm_activation::Compile {
        crate::staged::wasm_activation::Compile::Leave
    }

    #[inline(always)]
    fn note_fallback(&mut self, function: u32) {
        self.store.has_compiled_function_or_note_fallback(self.program, function as usize);
    }
}
