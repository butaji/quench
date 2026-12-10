//! ProgramStore: per-program JavaScript and Wasm tier state.

use super::*;

#[derive(Clone)] // AUDIT(TOD-2542 #45) open work order (do it, then delete this comment; never delete it unfixed): delete this parallel tier enum; use the one TierState transition table in vm/tier_machine.rs for JS tiers.
pub enum JsTierState {
    Hot {
        observations: u8,
        numeric: u8,
    },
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
pub(super) enum JsEntryStep {
    Count,
    Promote,
    Compile,
    PromoteAndCompile,
}

impl JsEntryStep {
    pub(super) fn promotes(self) -> bool {
        matches!(self, Self::Promote | Self::PromoteAndCompile)
    }

    pub(super) fn compiles(self) -> bool {
        matches!(self, Self::Compile | Self::PromoteAndCompile)
    }
}

/// One tier-state table per program, indexed by function. Frontend-specific transitions and
/// artifacts stay typed, while JS and Wasm share the same state owner and
/// avoid carrying a second empty hash-map header in every program entry.
#[derive(Default)]
pub(super) enum JitTierManager {
    #[default]
    Empty,
    JavaScript(Vec<Option<JsTierState>>),
    Wasm(WasmTiers),
}

/// A Wasm program's tier state: its functions' hotness and selective artifacts, and the
/// module-wide lifecycle that ends selective tiering.
#[derive(Default)]
pub(super) struct WasmTiers {
    pub(super) functions: Vec<Option<WasmTierState>>,
    /// The root whose selective artifact holds each function one holds: a function's own,
    /// else the first installed. A call finds its code without visiting every artifact.
    pub(super) holders: Vec<Option<u32>>,
    pub(super) module: WasmModuleTier,
}

impl WasmTiers {
    /// Keeps `root`'s selective artifact, the holder of each function it holds that none held.
    pub(super) fn install(
        &mut self,
        root: u32,
        compiled: Rc<crate::vm::engine_types::CompiledProgram>,
    ) {
        for function in compiled.held_functions() {
            grown_slot(&mut self.holders, function).get_or_insert(root);
        }
        *grown_slot(&mut self.holders, root as usize) = Some(root);
        *grown_slot(&mut self.functions, root as usize) = Some(WasmTierState::Compiled(compiled));
    }
}

/// A Wasm module's lifecycle under `--jit`. It starts with no eager artifact, so a short use
/// pays for the few functions it runs hot; once `WasmModuleCompile` says it runs long, the
/// whole module compiles at once, as eager tiering would have from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WasmModuleTier {
    /// The work observed so far: entries from the VM (interpreted calls, and host calls into
    /// the module), and interpreted loop work as entries (`TIERS.wasm.backedges_per_entry`);
    /// and when the first came.
    Selective {
        work: u32,
        first: Option<std::time::Instant>,
    },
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
        Self::Selective {
            work: 0,
            first: None,
        }
    }
}

impl JitTierManager {
    /// Advance the Wasm call-hotness state. Both the lane handoff and the
    /// ordinary dispatcher call this transition owner, so the threshold and
    /// one-shot attempt bit have one implementation.
    pub(super) fn note_wasm_entry(
        &mut self,
        tiers: &Tiers,
        function: u32,
        lane_handoff: bool,
    ) -> bool {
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
    pub(super) fn note_wasm_backedges(&mut self, tiers: &Tiers, function: u32) {
        let Some(state) = self.wasm_mut_or_default(function) else {
            return;
        };
        if let WasmTierState::Counting(count) = state {
            *count = count
                .saturating_add(1)
                .min(tiers.wasm.promotion_entries - 1);
        }
    }

    pub(super) fn js(&self, function: u32) -> Option<&JsTierState> {
        match self {
            Self::JavaScript(functions) => functions.get(function as usize)?.as_ref(),
            Self::Empty | Self::Wasm(_) => None,
        }
    }

    pub(super) fn js_mut(&mut self, function: u32) -> Option<&mut JsTierState> {
        match self {
            Self::JavaScript(functions) => functions.get_mut(function as usize)?.as_mut(),
            Self::Empty | Self::Wasm(_) => None,
        }
    }

    pub(super) fn js_insert(&mut self, function: u32, state: JsTierState) -> bool {
        if matches!(self, Self::Empty) {
            *self = Self::JavaScript(Vec::new());
        }
        match self {
            Self::JavaScript(functions) => {
                let slot = grown_slot(functions, function as usize);
                if slot.is_none() {
                    *slot = Some(state);
                    true
                } else {
                    false
                }
            }
            Self::Empty | Self::Wasm(_) => false,
        }
    }

    pub(super) fn js_values(&self) -> impl Iterator<Item = &JsTierState> {
        let functions = match self {
            Self::JavaScript(functions) => Some(functions),
            Self::Empty | Self::Wasm(_) => None,
        };
        functions.into_iter().flatten().flatten()
    }

    pub(super) fn wasm(&self, function: u32) -> Option<&WasmTierState> {
        match self {
            Self::Wasm(tiers) => tiers.functions.get(function as usize)?.as_ref(),
            Self::Empty | Self::JavaScript(_) => None,
        }
    }

    pub(super) fn wasm_mut_or_default(&mut self, function: u32) -> Option<&mut WasmTierState> {
        if matches!(self, Self::Empty) {
            *self = Self::Wasm(WasmTiers::default());
        }
        match self {
            Self::Wasm(tiers) => Some(
                grown_slot(&mut tiers.functions, function as usize)
                    .get_or_insert_with(WasmTierState::default),
            ),
            Self::Empty | Self::JavaScript(_) => None,
        }
    }

    /// The selective artifact holding `function` (`WasmTiers::holders`).
    pub(super) fn wasm_holding(
        &self,
        function: u32,
    ) -> Option<&Rc<crate::vm::engine_types::CompiledProgram>> {
        let Self::Wasm(tiers) = self else { return None };
        let root = tiers.holders.get(function as usize)?.as_ref()?;
        tiers.functions.get(*root as usize)?.as_ref()?.compiled()
    }

    pub(super) fn wasm_values(&self) -> impl Iterator<Item = &WasmTierState> {
        let functions = match self {
            Self::Wasm(tiers) => Some(&tiers.functions),
            Self::Empty | Self::JavaScript(_) => None,
        };
        functions.into_iter().flatten().flatten()
    }

    pub(super) fn wasm_tiers_mut(&mut self) -> Option<&mut WasmTiers> {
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
    pub(super) fn note_wasm_module_work(&mut self, work: u32, policy: WasmModuleCompile) -> bool {
        match self.wasm_tiers_mut().map(|tiers| &mut tiers.module) {
            Some(WasmModuleTier::Selective {
                work: observed,
                first,
            }) => {
                let first = *first.get_or_insert_with(std::time::Instant::now);
                let before = *observed;
                *observed = observed.saturating_add(work);
                // A passed time bound counts as the work bound from then on, so every later
                // entry, whichever path observes it, finds the compile due.
                if *observed / WASM_JIT_MODULE_CLOCK_INTERVAL
                    != before / WASM_JIT_MODULE_CLOCK_INTERVAL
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
    /// compiles, and a long one would throw them away at its whole compile.  // AUDIT(TOD-2542 #71d) open work order (do it, then delete this comment; never delete it unfixed): derive this from one match on (tier, policy) shared with the tier table, not separate checks.
    pub(super) fn wasm_promotes_roots(&self, policy: WasmModuleCompile) -> bool {
        !self.wasm_module_declined()
            && (policy == WasmModuleCompile::NEVER || !self.wasm_module_selective())
    }

    pub(super) fn wasm_module_declined(&self) -> bool {
        matches!(self, Self::Wasm(tiers) if tiers.module == WasmModuleTier::Declined)
    }

    pub(super) fn wasm_module_selective(&self) -> bool {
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
    pub(super) fn claim_wasm_module_escalation(&mut self) -> Option<(usize, usize)> {
        let tiers = match self {
            Self::Wasm(tiers) => tiers,
            Self::Empty | Self::JavaScript(_) => return None,
        };
        if matches!(
            tiers.module,
            WasmModuleTier::Whole | WasmModuleTier::Declined
        ) {
            return None;
        }
        tiers.module = WasmModuleTier::Whole;
        tiers.holders.clear();
        let retired = tiers
            .functions
            .iter_mut()
            .flatten()
            .filter_map(WasmTierState::take_compiled)
            .fold((0, 0), |(count, bytes), compiled| {
                (count + 1, bytes + compiled.mapped_bytes())
            });
        Some(retired)
    }

    pub(super) fn is_javascript(&self) -> bool {
        matches!(self, Self::JavaScript(_))
    }

    pub(super) fn is_wasm(&self) -> bool {
        matches!(self, Self::Wasm(_))
    }
}
