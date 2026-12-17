//! ProgramStore: wasm tier slots.

use super::*;

/// Coverage is compared in parts per thousand.
const COVERAGE_PER_MILLE: usize = 1000;

impl ProgramStore {

    /// Whether a root tier may take `function` of Wasm module `id` (`wasm_activation::offer_entry`):
    /// the module promotes its hot roots one by one, the function is small enough, and the code
    /// budget could keep the artifact (a compile it could not keep is work thrown away).
    pub fn wasm_root_admissible(&self, id: ProgramId, function: u32) -> bool {
        self.entry(id).is_some_and(|entry| {
            entry.residual.kind == crate::bytecode::ProgramKind::Wasm
                && entry
                    .jit_tiers
                    .wasm_promotes_roots(self.wasm_module_compile)
                && entry
                    .residual
                    .function_get(function as usize)
                    .is_some_and(|function| {
                        function.code.len()
                            <= crate::vm::tier_policy::MAX_JIT_TIER_BYTECODES_PER_FUNCTION
                    })
        }) && self.wasm_tier_has_room()
    }

    /// Records one entry of `function` of Wasm module `id` toward its root compile; whether the
    /// compile is due. The entry that reaches the threshold claims the one attempt, so repeated
    /// compile failures never turn hot calls into work; a `handoff` entry (the lane's, which
    /// hands the compile to the general loop) finds it due without claiming it.
    pub fn note_wasm_root_entry(&mut self, id: ProgramId, function: u32, handoff: bool) -> bool {
        let tiers = self.tiers;
        self.entry_mut(id)
            .is_some_and(|entry| {
                entry
                    .jit_tiers
                    .note_wasm_entry(tiers, &entry.unit_runs, function, handoff)
            })
    }

    /// Credit `function` with one interpreter entry's worth of loop work, short of the
    /// threshold: the entry that reaches it claims the compile (`note_wasm_tier_entry`), so
    /// promotion keeps one owner and a function compiles between calls, never inside a loop.
    pub fn note_wasm_tier_backedges(&mut self, id: ProgramId, function: u32) {
        let (policy, tiers) = (self.wasm_module_compile, self.tiers);
        if let Some(entry) = self.entry_mut(id) {
            entry.jit_tiers.note_wasm_module_work(1, policy);
            if entry.jit_tiers.wasm_promotes_roots(policy) {
                entry
                    .jit_tiers
                    .note_wasm_backedges(tiers, &entry.unit_runs, function);
            }
        }
    }

    /// Count an entry into a selective Wasm module from the VM; whether its whole-module
    /// compile is due (`WasmModuleTier`).
    pub fn note_wasm_module_entry(&mut self, id: ProgramId) -> bool {
        let policy = self.wasm_module_compile;
        self.entry_mut(id)
            .is_some_and(|entry| entry.jit_tiers.note_wasm_module_work(1, policy))
    }

    /// Whether Wasm module `id` starts in the interpreter at its first entry: always under the
    /// selective A/B arm, else when it is too large or has no loops or calls to repay compiling
    /// whole at once (`TIERS.wasm.eager_module_bytecodes`).
    pub fn wasm_module_starts_interpreted(&self, id: ProgramId) -> bool {
        self.wasm_module_compile == WasmModuleCompile::RootsOnly
            || self.entry(id).is_some_and(|entry| {
                module_starts_interpreted(
                    &entry.residual,
                    self.tiers.wasm.eager_module_bytecodes,
                    self.wasm_module_compile == WasmModuleCompile::EAGER,
                )
            })
    }

    /// Whether Wasm module `id` still runs selectively: its whole-module compile not yet
    /// claimed (`WasmModuleTier`).
    pub fn wasm_module_selective(&self, id: ProgramId) -> bool {
        self.entry(id)
            .is_some_and(|entry| entry.jit_tiers.wasm_module_selective())
    }

    /// Whether Wasm modules compile whole at their first entry: not under a selective A/B arm that
    /// keeps modules to their hot roots (`WasmModuleCompile::RootsOnly`).
    pub fn wasm_modules_compile_at_first_entry(&self) -> bool {
        self.wasm_module_compile != WasmModuleCompile::RootsOnly
    }

    /// Compile every Wasm module whole at its first entry (`WasmModuleCompile::EAGER`), unless
    /// a selective A/B arm keeps modules to their hot roots (`WasmModuleCompile::RootsOnly`).
    pub fn compile_wasm_modules_at_first_entry(&mut self) {
        if self.wasm_module_compile != WasmModuleCompile::RootsOnly {
            self.wasm_module_compile = WasmModuleCompile::EAGER;
        }
    }

    /// Keep every Wasm module to its hot roots (`WasmModuleCompile::RootsOnly`): tests of root
    /// promotion.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn keep_wasm_modules_selective(&mut self) {
        self.wasm_module_compile = WasmModuleCompile::RootsOnly;
    }

    /// Compile a Wasm module whole at `work`, never by time: a deterministic test policy.
    #[quench_macros::test_visible]
    #[cfg(any(all(test, not(quench_profiled)), feature = "test-support"))]
    pub(in crate::vm) fn compile_wasm_modules_after_work(&mut self, work: u32) {
        self.wasm_module_compile = WasmModuleCompile::AfterWork(work);
    }

    /// Record that the program's whole-module compile was claimed at its first call (eager
    /// tiering, or a diagnostic root mode), so selective escalation never repeats it.
    pub fn settle_wasm_module_tier(&mut self, id: ProgramId) {
        if let Some(tiers) = self
            .entry_mut(id)
            .and_then(|entry| entry.jit_tiers.wasm_tiers_mut())
            && tiers.module != WasmModuleTier::Declined
        {
            tiers.module = WasmModuleTier::Whole;
        }
    }

    /// Whether `compiled`, a whole compile of the Wasm module `id`, holds code for less than
    /// `WASM_MODULE_MIN_COVERAGE` of its bytecodes. JavaScript programs are never short.
    pub(super) fn wasm_module_coverage_short(
        &self,
        id: ProgramId,
        compiled: &crate::vm::engine_types::CompiledProgram,
    ) -> bool {
        let Some(entry) = self.entry(id) else {
            return false;
        };
        if entry.residual.kind != crate::bytecode::ProgramKind::Wasm
            || entry.residual.functions.len() < WASM_MODULE_WEIGHED_FUNCTIONS
        {
            return false;
        }
        let (mut held, mut total) = (0usize, 0usize);
        for index in 0..entry.residual.functions.len() {
            let Some(function) = entry.residual.function_get(index) else {
                continue;
            };
            total += function.code.len();
            if compiled.has_function(index) {
                held += function.code.len();
            }
        }
        held * COVERAGE_PER_MILLE < total * WASM_MODULE_MIN_COVERAGE
    }

    /// Claim a due whole-module compile (`WasmModuleTier::Whole`), releasing the
    /// selective artifacts it supersedes from the tier budget. Active native calls keep
    /// their own `Rc` through return, and an artifact's caches reach others only weakly.
    pub fn claim_wasm_module_escalation(&mut self, id: ProgramId) -> bool {
        let Some((artifacts, bytes)) = self
            .entry_mut(id)
            .and_then(|entry| entry.jit_tiers.claim_wasm_module_escalation())
        else {
            return false;
        };
        self.jit_code_cache
            .release(JitArtifactKind::WasmTierRoot, artifacts, bytes);
        true
    }

    pub fn wasm_tier(
        &self,
        id: ProgramId,
        function: u32,
    ) -> Option<Rc<crate::vm::engine_types::CompiledProgram>> {
        self.entry(id)?
            .jit_tiers
            .wasm(function)?
            .compiled()
            .cloned()
    }

    /// Find a root artifact whose static closure includes this function.
    pub fn wasm_tier_containing(
        &self,
        id: ProgramId,
        function: u32,
    ) -> Option<Rc<crate::vm::engine_types::CompiledProgram>> {
        self.entry(id)?.jit_tiers.wasm_holding(function).cloned()
    }

    /// Find a selective tier with the requested function in the currently
    /// executing artifact. Indirect-call promotion can place both caller and
    /// profile-selected target in one closure; prefer that closure so the
    /// native call does not bounce through the baseline artifact.
    pub fn wasm_tier_for_artifact_containing(
        &self,
        id: ProgramId,
        function: usize,
        artifact: *const crate::vm::engine_types::CompiledProgram,
    ) -> Option<Rc<crate::vm::engine_types::CompiledProgram>> {
        self.entry(id)?
            .jit_tiers
            .wasm_values()
            .filter_map(WasmTierState::compiled)
            .find(|compiled| {
                std::ptr::eq(Rc::as_ptr(compiled), artifact) && compiled.has_function(function)
            })
            .cloned()
    }

    /// Whether the code budget could still retain a Wasm tier artifact: a compile it could not
    /// keep is work thrown away (sqlite3-wasm `--jit`: hundreds of root compiles after the
    /// tier budget filled, 15 s of its first iteration).
    pub fn wasm_tier_has_room(&self) -> bool {
        self.jit_code_cache
            .can_retain(JitArtifactKind::WasmTierRoot, JIT_MIN_ARTIFACT_BYTES)
    }

    /// Retain one compiled root closure if the VM-wide tier budget permits
    /// it. Active calls retain their own Rc through native return.
    pub fn install_wasm_tier(
        &mut self,
        id: ProgramId,
        root: u32,
        compiled: Rc<crate::vm::engine_types::CompiledProgram>,
    ) -> bool {
        if !compiled.has_function(root as usize) {
            return false;
        }
        let Some(entry) = self.entry(id) else {
            return false;
        };
        if entry.jit_tiers.is_javascript() {
            return false;
        }
        if entry
            .jit_tiers
            .wasm(root)
            .is_some_and(|state| state.compiled().is_some())
        {
            return true;
        }
        let bytes = compiled.mapped_bytes();
        if !self.retain_wasm_tier_bytes(bytes) {
            return false;
        }
        let entry = self.entry_mut(id).expect("entry checked above");
        let Some(tiers) = entry.jit_tiers.wasm_tiers_mut() else {
            self.jit_code_cache
                .release(JitArtifactKind::WasmTierRoot, 1, bytes);
            return false;
        };
        tiers.install(root, compiled);
        true
    }

    /// Charges `bytes` of a Wasm tier root to the shared JIT budget when it fits.
    fn retain_wasm_tier_bytes(&mut self, bytes: usize) -> bool {
        if !self
            .jit_code_cache
            .can_retain(JitArtifactKind::WasmTierRoot, bytes)
        {
            return false;
        }
        let retained = self
            .jit_code_cache
            .retain(JitArtifactKind::WasmTierRoot, bytes);
        debug_assert!(retained, "shared JIT budget changed during Wasm admission");
        true
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn wasm_tier_state(
        &self,
        id: ProgramId,
        function: u32,
    ) -> Option<WasmTierState> {
        self.entry(id)
            .and_then(|entry| entry.jit_tiers.wasm(function))
            .cloned()
    }
}

/// Whether `code` starts interpreted: any lazy module when non-eager or above `limit` (without
/// forcing dormant bodies to lower), else modules exceeding `limit` bytecodes or lacking loops/calls.
fn module_starts_interpreted(
    code: &crate::bytecode::ResidualProgram,
    limit: usize,
    eager: bool,
) -> bool {
    if let Some(lazy) = &code.wasm_lazy
        && (!eager || lazy.code_bytes_len() > limit)
    {
        return true;
    }
    let mut total = 0usize;
    let mut has_work = false;
    for index in 0..code.functions.len() {
        let Some(function) = code.function_get(index) else {
            continue;
        };
        total += function.code.len();
        if total > limit {
            return true;
        }
        has_work |= function.loops()
            || function
                .instructions()
                .any(|instr| instr.effect().contains(quench_rows::effects::Effects::CALLS_JS));
    }
    !eager && !has_work
}
