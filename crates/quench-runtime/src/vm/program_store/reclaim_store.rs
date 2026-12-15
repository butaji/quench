//! ProgramStore: reclaim store.

use super::*;
use crate::bitset::BitSet;

impl ProgramStore {
    /// Inserts dynamic code that `reclaim_unreferenced` may later drop.
    pub(crate) fn insert_reclaimable_shared(
        &mut self,
        program: Rc<ResidualProgram>,
        footprint: usize,
    ) -> Option<ProgramId> {
        let id = self.insert_shared(program)?;
        if let Some(entry) = self.entry_mut(id) {
            entry.reclaimable = Some(footprint);
        }
        self.unchecked_reclaimable += 1;
        Some(id)
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn live_count(&self) -> usize {
        self.programs.iter().flatten().count()
    }

    /// Whether dynamic code may be reclaimable, including dropped host owners.
    pub(crate) fn has_unchecked_reclaimable(&self) -> bool {
        self.unchecked_reclaimable > 0
            || self
                .owned_scripts()
                .any(|(_, script)| script.owner.strong_count() == 0)
    }

    /// Marks the references an owned script keeps: its source, while it is owned or an instance lives,
    /// and its instances, while it is owned.
    fn mark_owned_script_references(&self, referenced: &mut BitSet) {
        for (source, script) in self.owned_scripts() {
            let owned = script.owner.strong_count() != 0;
            let live_instance = script
                .instances
                .iter()
                .any(|(_, id)| referenced.contains(id.index()));
            if owned || live_instance {
                referenced.checked_insert(source.index());
            }
            if owned {
                for (_, id) in &script.instances {
                    referenced.checked_insert(id.index());
                }
            }
        }
    }

    /// Counts the JIT tiers `entry` releases: its JS and Wasm tiers, and its baselines.
    fn tally_released_tiers(
        entry: &ProgramEntry,
        tiers: &mut (usize, usize, usize),
        rejected: &mut usize,
        wasm_tiers: &mut (usize, usize),
        wasm_baselines: &mut (usize, usize),
    ) {
        tiers.0 += entry
            .jit_tiers
            .js_values()
            .filter(|state| !matches!(state, JsTierState::Rejected { .. }))
            .count();
        *rejected += entry
            .jit_tiers
            .js_values()
            .filter(|state| matches!(state, JsTierState::Rejected { .. }))
            .count();
        for state in entry.jit_tiers.js_values() {
            if let JsTierState::Compiled(compiled) = state {
                tiers.1 += 1;
                tiers.2 += compiled.mapped_bytes();
            }
        }
        wasm_tiers.1 += entry
            .jit_tiers
            .wasm_values()
            .filter_map(WasmTierState::compiled)
            .map(|compiled| compiled.mapped_bytes())
            .sum::<usize>();
        wasm_tiers.0 += entry
            .jit_tiers
            .wasm_values()
            .filter(|state| state.compiled().is_some())
            .count();
        if let Some(compiled) = entry.compiled.as_ref().and_then(Option::as_ref) {
            wasm_baselines.0 += 1;
            wasm_baselines.1 += compiled.mapped_bytes();
        }
    }

    /// Drops every reclaimable program that `referenced` does not mark and that
    /// predates the previous pass. A program therefore survives the first pass
    /// after its insertion, while its first closure or frame is still being
    /// created. Returns the reclaimed ids.
    pub(crate) fn reclaim_unreferenced(&mut self, mut referenced: BitSet) -> Vec<ProgramId> {
        // Owning a Script retains its code and live-realm execution state. An
        // escaped function retains its source record even after the owner drops.
        self.mark_owned_script_references(&mut referenced);
        let previous_pass = self.reclaim_passes;
        self.reclaim_passes += 1;
        let tally = self.drop_unreferenced_slots(&referenced, previous_pass);
        self.settled_reclaimable_bytes = tally.settled;
        self.unchecked_reclaimable = tally.pending;
        self.js_jit_tracked_functions = self.js_jit_tracked_functions.saturating_sub(tally.tiers.0);
        self.js_jit_rejected_functions = self
            .js_jit_rejected_functions
            .saturating_sub(tally.rejected);
        self.jit_code_cache
            .release(JitArtifactKind::JsFunction, tally.tiers.1, tally.tiers.2);
        self.jit_code_cache.release(
            JitArtifactKind::WasmTierRoot,
            tally.wasm_tiers.0,
            tally.wasm_tiers.1,
        );
        self.jit_code_cache.release(
            JitArtifactKind::BaselineWasm,
            tally.wasm_baselines.0,
            tally.wasm_baselines.1,
        );
        if !tally.reclaimed.is_empty() {
            self.retain_live_eval_programs();
        }
        tally.reclaimed
    }

    /// Drops each reclaimable program that `referenced` does not mark and that predates
    /// `previous_pass`, tallying what it held.
    fn drop_unreferenced_slots(&mut self, referenced: &BitSet, previous_pass: u64) -> ReclaimTally {
        let mut tally = ReclaimTally::default();
        for (index, slot) in self.programs.iter_mut().enumerate() {
            let Some(entry) = slot else { continue };
            let Some(footprint) = entry.reclaimable else {
                continue;
            };
            // A program inserted after the marks were taken is not judged by them.
            if index >= referenced.len() || referenced.contains(index) {
                if entry.pass < previous_pass {
                    tally.settled = tally.settled.saturating_add(footprint);
                }
                continue;
            }
            if entry.pass >= previous_pass {
                tally.pending += 1;
                continue;
            }
            Self::tally_released_tiers(
                entry,
                &mut tally.tiers,
                &mut tally.rejected,
                &mut tally.wasm_tiers,
                &mut tally.wasm_baselines,
            );
            if let Some(code) = entry.residual.if_decoded()
                && let key = Rc::as_ptr(code) as usize
                && self.shared_ids.get(&key).copied() == ProgramId::from_index(index)
            {
                self.shared_ids.remove(&key);
            }
            crate::code_dependencies::retire(crate::code_dependencies::space::ROOT_CONSTANT, index as u32);
            *slot = None;
            self.context_epoch += 1;
            tally.reclaimed.extend(ProgramId::from_index(index));
        }
        tally
    }

    pub(crate) fn reset(&mut self, main: Rc<ResidualProgram>) -> ProgramId {
        self.global_eval_programs.clear();
        self.direct_eval_programs.clear();
        self.strict_direct_eval_code.clear();
        self.owned_scripts.clear();
        self.programs.clear();
        self.shared_ids.clear();
        self.context_epoch += 1;
        self.unchecked_reclaimable = 0;
        self.js_jit_tracked_functions = 0;
        self.js_jit_rejected_functions = 0;
        self.jit_code_cache = JitCodeCacheBudget::default();
        if let Some(diagnostics) = &mut self.js_jit_diagnostics {
            diagnostics.clear();
        }
        let module = main.is_module();
        let id = self.insert_shared(main).unwrap_or(ProgramId::MAIN);
        if module && let Some(entry) = self.entry_mut(id) {
            entry.module = true;
        }
        id
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn insert(&mut self, program: ResidualProgram) -> Option<ProgramId> {
        self.insert_shared(Rc::new(program))
    }

    #[quench_macros::test_visible]
    pub(crate) fn find_shared(&self, program: &Rc<ResidualProgram>) -> Option<ProgramId> {
        if let Some(&id) = self.shared_ids.get(&(Rc::as_ptr(program) as usize)) {
            return Some(id);
        }
        // A program a snapshot restored is not in the index. Only a decoded one can be the
        // caller's code: the caller's `Rc` exists only once the residual is decoded, so the scan
        // decodes nothing.
        self.programs
            .iter()
            .position(|entry| {
                entry
                    .as_ref()
                    .and_then(|entry| entry.residual.if_decoded())
                    .is_some_and(|code| Rc::ptr_eq(code, program))
            })
            .and_then(ProgramId::from_index)
    }

    /// A function compiles again on its first call; until then it keeps only its header.
    /// A program other owners share keeps its records.
    fn release_shared_records(program: &mut Rc<ResidualProgram>) {
        if let Some(program) = Rc::get_mut(program) {
            program.release_replayable_records();
        }
    }

    #[quench_macros::test_visible]
    pub(crate) fn insert_shared(&mut self, mut program: Rc<ResidualProgram>) -> Option<ProgramId> {
        let id = ProgramId::from_index(self.programs.len())?;
        Self::release_shared_records(&mut program);
        self.context_epoch += 1;
        self.shared_ids
            .entry(Rc::as_ptr(&program) as usize)
            .or_insert(id);
        let entry = self.fresh_shared_entry(program);
        self.programs.push(Some(entry));
        Some(id)
    }

    /// Eval code keeps the origin it was compiled for; other shared code is compiled from source.
    fn shared_origin(program: &ResidualProgram) -> CompilationOrigin {
        if program.kind == crate::bytecode::ProgramKind::Eval {
            CompilationOrigin::Eval { caller: None }
        } else {
            CompilationOrigin::Source
        }
    }

    /// The entry of a freshly inserted shared program: no tiers or compiled code yet, and the
    /// current reclaim pass.
    fn fresh_shared_entry(&self, program: Rc<ResidualProgram>) -> Box<ProgramEntry> {
        // Sized by the sites the program has: a chunk's sites, appended later, grow it.
        let regexp_literals = vec![None; program.regexp_literal_sites.len()];
        let unit_runs = unit_run_counts(program.functions.capacity());
        let loop_flags = zeroed_counts(program.functions.capacity());
        let origin = Self::shared_origin(&program);
        let residual = Residual::decoded(program);
        let heads = loop_heads(&residual);
        let loop_runs = unit_run_counts(heads.len());
        Box::new(ProgramEntry {
            residual,
            wasm_signatures: None,
            constants: Vec::new().into(),
            const_arrays: FxHashMap::default(),
            function_sources: Vec::new(),
            regexp_literals,
            regexp_receivers: Vec::new(),
            regexp_arguments: Vec::new(),
            module_environment: None,
            import_meta: None,
            module_imports: Vec::new(),
            root_slots: std::cell::OnceCell::new(),
            root_bindings: std::cell::OnceCell::new(),
            root_constants: root_constants::RootConstants::default(),
            module: false,
            views_in_lane: LaneViews::default(),
            raw_masks: Default::default(),
            js_entry_facts: JsEntryFactsTable::default(),
            unit_runs,
            loop_heads: heads,
            loop_runs,
            loop_flags,
            compiled: None,
            jit_tiers: JitTierManager::default(),
            scope: ProgramScope::Own,
            origin,
            script_or_module: None,
            reclaimable: None,
            pass: self.reclaim_passes,
            minor_root_traces: PromotionAge::OLDEST.minors(),
        })
    }
}

/// What one reclaim pass dropped: the JIT tiers and code it released, the bytes its settled
/// programs still hold, and the reclaimable programs it left for a later pass.
#[derive(Default)]
struct ReclaimTally {
    reclaimed: Vec<ProgramId>,
    tiers: (usize, usize, usize),
    rejected: usize,
    wasm_tiers: (usize, usize),
    wasm_baselines: (usize, usize),
    settled: usize,
    pending: usize,
}
