//! ProgramStore: js jit entry records.

use super::*;

impl ProgramStore {
    /// What the JavaScript tier finds at the entries of `function` (`JsEntryFacts`), derived on
    /// its first entry.
    pub fn js_entry_facts(
        &self,
        id: ProgramId,
        function: u32,
    ) -> Option<Rc<crate::vm::engine_types::JsEntryFacts>> {
        let entry = self.entry(id)?;
        let body = entry.residual.function_get(function as usize)?;
        let cells = entry
            .js_entry_facts
            .0
            .get_or_init(|| zeroed_entry_facts(entry.residual.functions.capacity()));
        Some(Rc::clone(cells.get(function as usize)?.get_or_init(|| {
            let facts = crate::vm::engine_types::JsEntryFacts::of(
                &entry.residual,
                body,
                !(self.tiers.stress || cfg!(any(test, feature = "test-support"))),
            ); // tests pin tiny fixtures
            #[cfg(any(test, feature = "test-support"))]
            let facts = if self.js_entry_specializations_enabled {
                facts
            } else {
                Default::default()
            };
            if facts.is_unset() {
                Rc::clone(&self.no_entry_facts)
            } else {
                Rc::new(facts)
            }
        })))
    }

    /// The lane view of `function`, derived by `derive` on first use from the
    /// immutable residual and the program's constants.
    pub fn compiled(
        &self,
        id: ProgramId,
    ) -> Option<Option<Rc<crate::vm::engine_types::CompiledProgram>>> {
        self.entry(id)?.compiled.clone()
    }

    pub fn has_compiled_function_or_note_fallback(&self, id: ProgramId, function: usize) -> bool {
        self.entry(id)
            .and_then(|entry| entry.compiled.as_ref()?.as_ref())
            .is_some_and(|program| program.has_function_or_note_fallback(function))
    }

    pub fn set_compiled(
        &mut self,
        id: ProgramId,
        compiled: Option<Rc<crate::vm::engine_types::CompiledProgram>>,
    ) {
        if let Some(previous_bytes) = self
            .entry(id)
            .and_then(|entry| entry.compiled.as_ref())
            .and_then(Option::as_ref)
            .map(|previous| previous.mapped_bytes())
        {
            self.jit_code_cache
                .release(JitArtifactKind::BaselineWasm, 1, previous_bytes);
        }
        let declined = compiled
            .as_ref()
            .is_some_and(|compiled| self.wasm_module_coverage_short(id, compiled));
        let compiled = compiled.filter(|compiled| {
            !declined
                && self
                    .jit_code_cache
                    .retain(JitArtifactKind::BaselineWasm, compiled.mapped_bytes())
        });
        if declined
            && let Some(tiers) = self
                .entry_mut(id)
                .and_then(|entry| entry.jit_tiers.wasm_tiers_mut())
        {
            tiers.module = WasmModuleTier::Declined;
        }
        if let Some(entry) = self.entry_mut(id) {
            entry.compiled = Some(compiled);
        }
    }

    /// Whether the whole compile of program `id` holds `function`, borrow-only.
    pub fn has_compiled_function(&self, id: ProgramId, function: usize) -> bool {
        self.entry(id)
            .and_then(|entry| entry.compiled.as_ref()?.as_ref())
            .is_some_and(|program| program.has_function(function))
    }

    /// Record the input guard outcome. Promotion checks only at prespecified
    /// sample sizes; exact binomial cutoffs spend alpha across those looks.
    pub fn note_js_function_entry(
        &mut self,
        id: ProgramId,
        function: u32,
        numeric: bool,
        first_entry_candidate: bool,
    ) -> bool {
        let (compiled_functions, tiers) = (self.jit_code_cache.js_functions, self.tiers);
        let can_track = self.js_jit_tracked_functions < JS_JIT_MAX_TRACKED_FUNCTIONS;
        let Some(entry) = self.entry_mut(id) else {
            return false;
        };
        let already_tracked = entry.jit_tiers.js(function).is_some();
        let step = entry.jit_tiers.note_js_entry(
            tiers,
            function,
            numeric,
            first_entry_candidate,
            compiled_functions,
            can_track,
        );
        if !already_tracked && entry.jit_tiers.js(function).is_some() {
            self.js_jit_tracked_functions += 1;
        } else if !can_track && !already_tracked {
            self.js_jit_tracking_exhaustions = self.js_jit_tracking_exhaustions.saturating_add(1);
        }
        if step.promotes() {
            self.record_js_jit_promotion(id, function);
        }
        step.compiles()
    }

    /// Memoize an unsupported bytecode shape separately from tier candidates.
    /// Cold bootstrap helpers therefore cannot consume the hot-function
    /// promotion table. Return its accumulated count only once diagnostic
    /// reporting becomes useful.
    pub(in crate::vm) fn reject_js_function(
        &mut self,
        id: ProgramId,
        function: u32,
        reason: &'static str,
    ) -> Option<u64> {
        let can_reject = self.js_jit_rejected_functions < JS_JIT_MAX_REJECTED_FUNCTIONS;
        let entry = self.entry_mut(id)?;
        let mut inserted = false;
        let count =
            if let Some(JsTierState::Rejected { entries, .. }) = entry.jit_tiers.js_mut(function) {
                *entries = entries.saturating_add(1);
                *entries
            } else {
                if !can_reject {
                    return None;
                }
                inserted = entry
                    .jit_tiers
                    .js_insert(function, JsTierState::Rejected { entries: 1, reason });
                if !inserted {
                    return None;
                }
                1
            };
        if inserted {
            self.js_jit_rejected_functions += 1;
        }
        (count >= JS_JIT_REJECTION_DIAGNOSTIC_ENTRIES).then_some(count)
    }

    pub(in crate::vm) fn note_js_rejected_entry(
        &mut self,
        id: ProgramId,
        function: u32,
    ) -> Option<(u64, &'static str)> {
        let JsTierState::Rejected { entries, reason } =
            self.entry_mut(id)?.jit_tiers.js_mut(function)?
        else {
            return None;
        };
        *entries = entries.saturating_add(1);
        (*entries >= JS_JIT_REJECTION_DIAGNOSTIC_ENTRIES).then_some((*entries, *reason))
    }

    /// Counts, in the diagnostics report, an entry of a function no tier path claims: its entries
    /// and, once rejected, its reason. The entry takes its general path whatever this finds.
    pub fn observe_unclaimed_entry(
        &mut self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
        parameters: &[Value],
    ) {
        if self.js_jit_diagnostics.is_none() {
            return;
        }
        let Some(body) = program.function_get(function as usize) else {
            return;
        };
        let Some(arguments) = parameters.get(..usize::from(body.params)) else {
            return;
        };
        let numeric = arguments.iter().all(|value| value.as_number().is_some());
        let rejected = matches!(
            self.js_tier_ref(id, function),
            Some(JsTierState::Rejected { .. })
        )
        .then(|| self.note_js_rejected_entry(id, function))
        .flatten();
        let reported = match rejected {
            Some(rejection) => Some(rejection),
            None if self.js_tier_ref(id, function).is_none() => {
                let reason = crate::vm::engine_calls::candidate_rejection_reason(program, function);
                self.reject_js_function(id, function, reason)
                    .map(|entries| (entries, reason))
            }
            None => None,
        };
        if let Some((entries, reason)) = reported {
            self.record_js_jit_entry(id, function, numeric, body.params);
            self.record_js_jit_rejection(id, function, reason, entries);
        }
    }

    pub fn record_js_jit_entry(
        &mut self,
        id: ProgramId,
        function: u32,
        numeric: bool,
        parameter_count: u16,
    ) {
        self.record_js_jit_counter_entry(id, function, Some(numeric), parameter_count);
    }

    #[inline(always)]
    pub fn record_js_jit_lane_entry(&mut self, id: ProgramId, function: u32) {
        if self.js_jit_diagnostics.is_some() {
            self.record_diagnosed_lane_entry(id, function);
        }
    }

    #[inline(never)]
    pub(super) fn record_diagnosed_lane_entry(&mut self, id: ProgramId, function: u32) {
        let params = self
            .entry(id)
            .and_then(|entry| entry.residual.function_get(function as usize))
            .map_or(0, |body| body.params);
        self.record_js_jit_counter_entry(id, function, None, params);
    }

    pub(super) fn record_js_jit_counter_entry(
        &mut self,
        id: ProgramId,
        function: u32,
        numeric: Option<bool>,
        parameter_count: u16,
    ) {
        let key = (id.raw(), function);
        let Some(diagnostics) = self.js_jit_diagnostics.as_ref() else {
            return;
        };
        if diagnostics.contains_key(&key) {
            if let Some(counters) = self
                .js_jit_diagnostics
                .as_mut()
                .and_then(|diagnostics| diagnostics.get_mut(&key))
            {
                update_js_jit_counters(counters, parameter_count, numeric);
            }
            return;
        }
        if diagnostics.len() >= JS_JIT_MAX_DIAGNOSTIC_FUNCTIONS {
            return;
        }
        let (source_name, function_name, instruction_count, opcode_counts, guard_census) = self
            .entry(id)
            .map(|entry| {
                let slot = entry.residual.functions.get(function as usize);
                let function_code = slot.and_then(|slot| slot.record());
                let function_name = slot
                    .and_then(|slot| slot.header().name.or_else(|| slot.header().inferred_name))
                    .and_then(|atom| {
                        let index = atom as usize;
                        (index < entry.residual.atoms.len())
                            .then(|| entry.residual.atoms[index].to_owned())
                    })
                    .unwrap_or_default();
                let instruction_count = function_code.map_or(0, |function| {
                    u32::try_from(function.code.len()).unwrap_or(u32::MAX)
                });
                let mut opcode_counts = vec![0_u32; crate::bytecode::OPCODE_COUNT];
                if let Some(function) = function_code {
                    for instruction in &function.code {
                        let opcode = instruction.as_wide().op() as usize;
                        opcode_counts[opcode] = opcode_counts[opcode].saturating_add(1);
                    }
                }
                let opcode_counts = opcode_counts
                    .into_iter()
                    .enumerate()
                    .filter(|&(_opcode, count)| count != 0)
                    .map(|(opcode, count)| (u16::try_from(opcode).unwrap_or(u16::MAX), count))
                    .collect();
                // This is a bytecode-site census, not a claim that a site is
                // pure, redundant, or safe to remove. Predicate purity and
                // path implication need separate proofs before optimization.
                let mut guard_census = (0_u32, 0_u32, 0_u32, 0_u32);
                if let Some(function) = function_code {
                    for instruction in &function.code {
                        let instruction = instruction.as_wide();
                        let op = instruction.op();
                        // merge: the guard census counts conditional jumps (JumpFalse, JumpTrue, JumpBinaryFalse) and their comparison operator, as HEAD's JumpIf/CompareJump arms did.
                        if crate::staged::conditional_jump(op) {
                            guard_census.0 = guard_census.0.saturating_add(1);
                            if crate::staged::compare_jump(op) {
                                count_comparison_guard(
                                    &mut guard_census,
                                    instruction.binary_operator_field(),
                                )
                            }
                        } else if crate::staged::computes_unary(op)
                            && instruction.unary_operator()
                                == oxc_ast::ast::UnaryOperator::Typeof as u32
                        {
                            guard_census.1 = guard_census.1.saturating_add(1);
                        } else if crate::staged::binary(op) {
                            count_comparison_guard(&mut guard_census, instruction.binary_operator())
                        }
                    }
                }
                (
                    entry.residual.source_name.clone(),
                    function_name,
                    instruction_count,
                    opcode_counts,
                    guard_census,
                )
            })
            .unwrap_or_default();
        if let Some(diagnostics) = self.js_jit_diagnostics.as_mut() {
            let counters = diagnostics.entry(key).or_default();
            counters.source_name = Some(source_name.into_boxed_str());
            counters.function_name = Some(function_name.into_boxed_str());
            counters.parameter_count = parameter_count;
            counters.instruction_count = instruction_count;
            counters.opcode_counts = opcode_counts;
            counters.guard_conditional_branches = guard_census.0;
            counters.guard_typeof_ops = guard_census.1;
            counters.guard_strict_comparisons = guard_census.2;
            counters.guard_relational_comparisons = guard_census.3;
            if let Some(numeric) = numeric {
                counters.entries = counters.entries.saturating_add(1);
                counters.numeric_entries =
                    counters.numeric_entries.saturating_add(u64::from(numeric));
            } else {
                counters.lane_entries = counters.lane_entries.saturating_add(1);
            }
        }
    }

    pub(super) fn record_js_jit_promotion(&mut self, id: ProgramId, function: u32) {
        if let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        {
            counters.promotions = counters.promotions.saturating_add(1);
        }
    }

    pub fn record_js_jit_compile(
        &mut self,
        id: ProgramId,
        function: u32,
        elapsed_ns: u64,
        code_bytes: usize,
        installed: bool,
        rejection: Option<&'static str>,
    ) {
        if let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        {
            counters.compile_attempts = counters.compile_attempts.saturating_add(1);
            counters.compile_successes = counters
                .compile_successes
                .saturating_add(u64::from(installed));
            counters.compile_ns = counters.compile_ns.saturating_add(elapsed_ns);
            counters.code_bytes = counters.code_bytes.saturating_add(code_bytes);
            if rejection.is_some() {
                counters.rejection_reason = rejection;
            }
        }
    }

    pub(in crate::vm) fn record_js_jit_rejection(
        &mut self,
        id: ProgramId,
        function: u32,
        reason: &'static str,
        entries: u64,
    ) {
        if let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        {
            counters.rejection_reason = Some(reason);
            counters.entries = entries;
        }
    }

    pub fn record_js_jit_native_entry(&mut self, id: ProgramId, function: u32) {
        if let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        {
            counters.native_entries = counters.native_entries.saturating_add(1);
        }
    }
}

fn update_js_jit_counters(
    counters: &mut JsJitCounters,
    parameter_count: u16,
    numeric: Option<bool>,
) {
    counters.parameter_count = parameter_count;
    if let Some(numeric) = numeric {
        counters.entries = counters.entries.saturating_add(1);
        counters.numeric_entries = counters.numeric_entries.saturating_add(u64::from(numeric));
    } else {
        counters.lane_entries = counters.lane_entries.saturating_add(1);
    }
}
