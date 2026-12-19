//! Compiling a Wasm program: roots, plans, builds and the installed code.

use super::*;
use quench_runtime::bitset::BitSet;

mod diagnostics;
mod placement;
mod selection;

use diagnostics::{report_body_memory, wasm_jit_diagnostics};
use placement::{CodeLayout, link_wasm_calls, place_functions};
use selection::{close_selection, root_only_selection};

/// The plans of a program's callable functions: each full plan, its interface, and the memory
/// slot they share, with whether the memory is guarded.
struct WasmPlans {
    full_plans: Vec<Option<Plan>>,
    plans: Vec<Option<Plan>>,
    memory_slot: Option<u32>,
    guarded: bool,
}

/// The indirect reference sites of the callable functions, numbered for their caches.
struct ReferenceSites {
    site_ids: Vec<Vec<(usize, usize)>>,
    call_sites: Vec<ReferenceCallSiteDiagnostics>,
    cache_sites: Vec<(usize, usize, u32)>,
    cache_count: usize,
}

/// A compile's settled state: its plans and memory, and the reference sites and entry cells that
/// its code reads and fills.
struct WasmSettled {
    count: usize,
    plans: Vec<Option<Plan>>,
    full_plans: Vec<Option<Plan>>,
    memory_slot: Option<u32>,
    guarded: bool,
    fixed_base: Option<i32>,
    references: ReferenceSites,
    entry_cells: Box<[std::cell::Cell<usize>]>,
}

#[quench_macros::ext(WasmCompileVm)]
impl Vm {
    /// `compile_program_with_diagnostics_and_root_mode`'s route, which `jit_routes` installs.
    fn compile_wasm_program(
        &self,
        program: ProgramId,
        env: Value,
        diagnostics: Diagnostics,
        root: Option<usize>,
        root_only: bool,
        unit: admission::CompiledUnit,
    ) -> Option<CompiledProgram> {
        let _ = unit;
        let compile_started = diagnostics.then(quench_runtime::clock::host_instant);
        let (layout, settled) =
            self.build_wasm_layout(program, env, diagnostics, (root, root_only))?;
        quench_alloc::release_scratch_phase();
        quench_alloc::release_all_empty_pages();
        let installed =
            self.install_wasm_program(program, compile_started, diagnostics, layout, settled);
        quench_alloc::release_all_empty_pages();
        quench_alloc::release_scratch_phase();
        installed
    }

    /// Settles plans and lowers/links bodies inside the scratch allocator so transient IR and
    /// layout buffers leave before `install_wasm_program` allocates the persistent artifact.
    fn build_wasm_layout(
        &self,
        program: ProgramId,
        env: Value,
        diagnostics: Diagnostics,
        (root, root_only): (Option<usize>, bool),
    ) -> Option<(CodeLayout, WasmSettled)> {
        let _scratch = super::wasm_compile::WasmScratchThread::enter();
        let code = self.programs.get(program)?;
        let compile_rejections =
            diagnostics.then(|| std::cell::RefCell::new(vec![None; code.functions.len()]));
        let (mut analysis, plans) = self.settle_compile(
            (program, env),
            &code,
            (root, root_only),
            diagnostics,
            compile_rejections.as_ref(),
        )?;
        quench_alloc::release_scratch_phase();
        let (isa, mut settled) =
            self.wasm_settled(env, &code, plans, (root, root_only), diagnostics)?;
        let layout = self.lay_out_wasm_bodies(
            &mut analysis,
            &code,
            &mut settled,
            isa.as_deref(),
            (root, diagnostics),
        )?;
        Some((layout, settled))
    }

    /// Settles the plans of the functions a compile takes, with the analysis that settled them;
    /// `None` when no plan is admitted.
    fn settle_compile<'a>(
        &'a self,
        (program, env): (ProgramId, Value),
        code: &'a ResidualProgram,
        (root, root_only): (Option<usize>, bool),
        diagnostics: Diagnostics,
        rejections: Option<&'a std::cell::RefCell<Vec<Option<String>>>>,
    ) -> Option<(Analysis<'a>, WasmPlans)> {
        let count = code.functions.len();
        let allowed =
            self.selected_wasm_functions(program, env, code, root, root_only, diagnostics)?;
        let mut analysis = wasm_analysis(self, program, code, env, root, root_only, rejections);
        let plans = self.settle_wasm_plans(&mut analysis, env, &allowed);
        analysis.grows_memory = wasm_growth::growing_functions(
            code,
            count,
            self.wasm_memory_shared(env, plans.memory_slot),
        );
        if !wasm_plans_admitted(&plans.plans, root) {
            return None;
        }
        Some((analysis, plans))
    }

    /// The ISA and the settled inputs of a compile whose plans are `plans`: the fixed base, the
    /// reference sites and the entry cells.
    fn wasm_settled(
        &self,
        env: Value,
        code: &ResidualProgram,
        plans: WasmPlans,
        (root, root_only): (Option<usize>, bool),
        diagnostics: Diagnostics,
    ) -> Option<(
        Option<std::sync::Arc<dyn quench_emit::codegen::isa::TargetIsa>>,
        WasmSettled,
    )> {
        // Under `--b-jit` no Cranelift code is generated, so no ISA is created.
        let base_only = crate::compiled::admission::wasm_stencils_only();
        let count = code.functions.len();
        let fixed_base = self.wasm_fixed_base(env, plans.guarded, plans.memory_slot);
        let isa = self.wasm_isa(root, root_only, diagnostics, base_only)?;
        let references = wasm_reference_sites(
            code,
            count,
            &plans.plans,
            &plans.full_plans,
            diagnostics,
        )?;
        let entry_cells = (0..count).map(|_| std::cell::Cell::new(0)).collect();
        let settled = WasmSettled {
            count,
            plans: plans.plans,
            full_plans: plans.full_plans,
            memory_slot: plans.memory_slot,
            guarded: plans.guarded,
            fixed_base,
            references,
            entry_cells,
        };
        Some((isa, settled))
    }

    /// Generates each function's body (optimized under `isa`, else stitched from the baseline) and
    /// lays the bodies out with their calls linked.
    fn lay_out_wasm_bodies(
        &self,
        analysis: &mut Analysis<'_>,
        code: &ResidualProgram,
        settled: &mut WasmSettled,
        isa: Option<&dyn quench_emit::codegen::isa::TargetIsa>,
        (root, diagnostics): (Option<usize>, Diagnostics),
    ) -> Option<CodeLayout> {
        let base_only = crate::compiled::admission::wasm_stencils_only();
        let mut bodies =
            self.optimized_bodies(analysis, code, settled, isa, diagnostics)?;
        quench_alloc::release_scratch_phase();
        let mut stitched = baseline_stitches(analysis, code, settled, base_only);
        let mut layout = CodeLayout::new(settled.count);
        place_functions(
            &mut layout,
            settled.count,
            root,
            diagnostics,
            &settled.plans,
            &mut bodies,
            &mut stitched,
            base_only,
        )?;
        link_wasm_calls(&mut layout)?;
        Some(layout)
    }

    /// The functions a compile may take: all of them without a root, the root alone for a root-only
    /// compile, else the root's static call closure with the profiled indirect targets.
    fn selected_wasm_functions(
        &self,
        program: ProgramId,
        env: Value,
        code: &ResidualProgram,
        root: Option<usize>,
        root_only: bool,
        diagnostics: Diagnostics,
    ) -> Option<BitSet> {
        let count = code.functions.len();
        let Some(root) = root else {
            return Some(BitSet::from_fn(count, |_| true));
        };
        if root_only {
            return root_only_selection(code, root, count, diagnostics);
        }
        let mut selected = BitSet::new(count);
        let mut pending = vec![root];
        close_selection(code, root, &mut selected, &mut pending, diagnostics)?;
        self.close_profiled_targets(
            program,
            env,
            code,
            root,
            &mut selected,
            &mut pending,
            diagnostics,
        )?;
        if !within_function_limit(&selected, root, diagnostics) {
            return None;
        }
        Some(selected)
    }

    /// A selective tier normally follows only statically known calls.
    /// Before this promotion, however, the eager artifact has already
    /// observed hot `call_indirect` targets. Add a bounded set of those
    /// callees from call sites inside this root's static closure; the
    /// generated call still keeps the dynamic resolver as its miss
    /// path.
    fn close_profiled_targets(
        &self,
        program: ProgramId,
        env: Value,
        code: &ResidualProgram,
        root: usize,
        selected: &mut BitSet,
        pending: &mut Vec<usize>,
        diagnostics: Diagnostics,
    ) -> Option<()> {
        let Some(baseline) = self.programs.compiled(program).flatten() else {
            return Some(());
        };
        let count = code.functions.len();
        let profiled_targets = baseline.profiled_indirect_targets(self, program, env, &*selected);
        for target in profiled_targets {
            if target >= count || selected.contains(target) {
                continue;
            }
            diagnostics.report(|| {
                format!("QUENCH_WASM_JIT_PROFILED_INDIRECT_TARGET root={root} function={target}")
            });
            pending.push(target);
        }
        close_selection(code, root, selected, pending, diagnostics)
    }

    /// The greatest fixpoint of the callable set: every allowed function is assumed to compile, and
    /// those that cannot are dropped until nothing changes.
    fn settle_wasm_plans(
        &self,
        analysis: &mut Analysis<'_>,
        env: Value,
        allowed: &BitSet,
    ) -> WasmPlans {
        loop {
            // Each callable function's full plan, which its compilation reads, and the
            // interfaces its callers read.
            let (full_plans, memory_slot) = analysis.settle_callable(allowed);
            let plans: Vec<Option<Plan>> = full_plans
                .iter()
                .map(|plan| plan.as_ref().map(Plan::interface))
                .collect();
            // Accesses may rely on the guard when the memory has one and
            // this host resumes guard faults.
            let stable_memory = self.wasm_memory_stable(env, memory_slot);
            let guarded = guard_trampoline().is_some() && stable_memory;
            // Callouts need a stable base, not fault-based bounds checks.
            // Hosts without a fault trampoline retain explicit bounds checks.
            if !analysis.callouts || stable_memory || memory_slot.is_none() {
                return WasmPlans {
                    full_plans,
                    plans,
                    memory_slot,
                    guarded,
                };
            }
            analysis.callouts = false;
        }
    }

    /// Whether the memory in `memory_slot` is bound to a guarded binding, so its accesses may rely
    /// on the guard.
    fn wasm_memory_stable(&self, env: Value, memory_slot: Option<u32>) -> bool {
        memory_slot.is_some_and(|slot| {
            self.heap_reads()
                .environment_slot(env, slot as usize)
                .and_then(|binding| guarded_memory(self, binding))
                .is_some()
        })
    }

    /// Whether the memory in `memory_slot` is shared.
    fn wasm_memory_shared(&self, env: Value, memory_slot: Option<u32>) -> bool {
        memory_slot.is_some_and(|slot| {
            self.heap_reads()
                .environment_slot(env, slot as usize)
                .and_then(|binding| self.heap_reads().get(binding))
                .is_some_and(|cell| matches!(cell, Cell::WasmMemory { bytes, .. } if matches!(**bytes, quench_runtime::wasm::memory::MemoryStorage::Shared(_))))
        })
    }

    /// The fixed base of a guarded memory's binding, when the memory is guarded.
    fn wasm_fixed_base(&self, env: Value, guarded: bool, memory_slot: Option<u32>) -> Option<i32> {
        guarded
            .then(|| {
                let binding = self
                    .heap_reads()
                    .environment_slot(env, memory_slot? as usize)?;
                displacement_base(guarded_memory(self, binding)?.0)
            })
            .flatten()
    }

    /// The target ISA of the optimizing tier: `None` (without an ISA) under `--b-jit`, where no
    /// Cranelift code is generated, and else the ISA of the root's opt level.
    fn wasm_isa(
        &self,
        root: Option<usize>,
        root_only: bool,
        diagnostics: Diagnostics,
        base_only: bool,
    ) -> Option<Option<std::sync::Arc<dyn quench_emit::codegen::isa::TargetIsa>>> {
        if base_only {
            return Some(None);
        }
        let level = jit_root_opt_level(root, root_only);
        diagnostics.report(|| format!("QUENCH_WASM_JIT_OPT_LEVEL {}", level.opt_level()));
        Some(Some(quench_emit::jit_backend::target_isa_level(
            level,
        )?))
    }

    /// The optimizing bodies of the callable functions, built largest first so the longest compile
    /// starts at once; bodies come back by index. Without an ISA there are none.
    fn optimized_bodies(
        &self,
        analysis: &mut Analysis<'_>,
        code: &ResidualProgram,
        settled: &mut WasmSettled,
        isa: Option<&dyn quench_emit::codegen::isa::TargetIsa>,
        diagnostics: Diagnostics,
    ) -> Option<Vec<Option<(Vec<u8>, Vec<Call>, Vec<u8>)>>> {
        let Some(isa) = isa else {
            return Some(Vec::new());
        };
        analysis.unrolls = program_unrolls(code);
        let analysis = &*analysis;
        let mut build_order: Vec<usize> = (0..settled.count)
            .filter(|&index| settled.plans[index].is_some())
            .collect();
        build_order.sort_by_key(|&index| std::cmp::Reverse(code.function(index).code.len()));
        let (plans, full_plans, site_ids, guarded, fixed_base) = (
            &settled.plans,
            &mut settled.full_plans,
            &settled.references.site_ids,
            settled.guarded,
            settled.fixed_base,
        );
        let build = build_order.into_iter().map(move |index| {
            let full_plan = full_plans[index].take()?;
            optimized_body(
                analysis,
                code,
                (plans, &site_ids[index]),
                &full_plan,
                (guarded, fixed_base),
                isa,
                diagnostics,
                index,
            )
        });
        compile_built_functions(isa, settled.count, self.memory_policy(), build)
    }

    /// Installs the placed code as the program's compiled form: its memory, entries and, when they
    /// are recorded, its diagnostics.
    fn install_wasm_program(
        &self,
        program: ProgramId,
        compile_started: Option<std::time::Instant>,
        diagnostics: Diagnostics,
        layout: CodeLayout,
        settled: WasmSettled,
    ) -> Option<CompiledProgram> {
        let code_memory = CodeMemory::new(&layout.bytes)?;
        let base = publish_installed_code(&code_memory, &layout, &settled.entry_cells);
        let mut positions = vec![NOT_COMPILED; settled.count].into_boxed_slice();
        let functions = installed_functions(settled.plans, layout.entries, base, &mut positions);
        let diagnostics = diagnostics.then(|| {
            wasm_jit_diagnostics(
                self,
                program,
                settled.count,
                functions.len(),
                layout.bytes.len(),
                code_memory.length(),
                compile_started,
                settled.references.call_sites,
            )
        });
        Some(CompiledProgram {
            _code: code_memory,
            table: body_table(&layout.offsets, base),
            _entry_cells: settled.entry_cells,
            functions,
            positions,
            memory_slot: settled.memory_slot,
            guarded: settled.guarded,
            fixed_base: settled.fixed_base,
            diagnostics,
            indirect_hits: indirect_profile::SiteHits::new(settled.references.cache_count),
            reference_cache_sites: settled.references.cache_sites,
        })
    }
}
#[path = "wasm_program/analysis.rs"]
mod analysis;

/// Publishes installed code at its memory's address, its perf map and its entries, and gives that
/// address.
fn publish_installed_code(
    code_memory: &CodeMemory,
    layout: &CodeLayout,
    entry_cells: &[std::cell::Cell<usize>],
) -> usize {
    let base = code_memory.pointer() as usize;
    write_perf_map("wasm-function", base, &layout.bytes, &layout.spans);
    publish_entries(entry_cells, &layout.entries, base);
    base
}
use analysis::*;

/// One callable function's optimizing body, with its entry, when it is planned and builds.
fn optimized_body(
    analysis: &Analysis<'_>,
    code: &ResidualProgram,
    (plans, reference_site_ids): (&[Option<Plan>], &[(usize, usize)]),
    full_plan: &Plan,
    (guarded, fixed_base): (bool, Option<i32>),
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    diagnostics: Diagnostics,
    index: usize,
) -> Option<(usize, ir::Function, ir::Function)> {
    let body_build_started = diagnostics.then(quench_runtime::clock::host_instant);
    let body_memory_before = body_build_started.and_then(|_| jit_memory_snapshot());
    let admission = wasm_admission()?;
    let built = WasmSpecializer {
        index,
        plans,
        full_plan,
        reference_site_ids,
        admitted: admission,
        tier: WasmTierChoice::Optimizing {
            entry: wasm_specializer::command::Entry::Vm,
            analysis,
            isa,
            guarded,
            fixed_base,
            diagnostics,
        },
    }
    .specialize(code);
    if let Some(started) = body_build_started {
        report_body_memory(index, started, body_memory_before);
    }
    let Ok(WasmResidual::Compiled(built, entry)) = built else {
        return None;
    };
    Some((index, *built, *entry))
}
#[path = "wasm_program/install.rs"]
mod install;
use install::*;
