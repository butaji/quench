//! Compiling a Wasm program: roots, plans, builds and the installed code.

use super::*;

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
        diagnostics_enabled: bool,
        root: Option<usize>,
        root_only: bool,
        unit: admission::CompiledUnit,
    ) -> Option<CompiledProgram> {
        let _ = unit;
        let code = self.programs.get(program)?;
        let compile_started = diagnostics_enabled.then(std::time::Instant::now);
        let compile_rejections =
            diagnostics_enabled.then(|| std::cell::RefCell::new(vec![None; code.functions.len()]));
        let (mut analysis, plans) = self.settle_compile(
            (program, env),
            &code,
            (root, root_only),
            diagnostics_enabled,
            compile_rejections.as_ref(),
        )?;
        let (isa, settled) =
            self.wasm_settled(env, &code, plans, (root, root_only), diagnostics_enabled)?;
        let layout = self.lay_out_wasm_bodies(
            &mut analysis,
            &code,
            &settled,
            isa.as_deref(),
            (root, diagnostics_enabled),
        )?;
        self.install_wasm_program(
            program,
            compile_started,
            diagnostics_enabled,
            layout,
            settled,
        )
    }

    /// Settles the plans of the functions a compile takes, with the analysis that settled them;
    /// `None` when no plan is admitted.
    fn settle_compile<'a>(
        &'a self,
        (program, env): (ProgramId, Value),
        code: &'a ResidualProgram,
        (root, root_only): (Option<usize>, bool),
        diagnostics_enabled: bool,
        rejections: Option<&'a std::cell::RefCell<Vec<Option<String>>>>,
    ) -> Option<(Analysis<'a>, WasmPlans)> {
        let count = code.functions.len();
        let allowed =
            self.selected_wasm_functions(program, env, code, root, root_only, diagnostics_enabled)?;
        let mut analysis = wasm_analysis(self, program, code, env, root, root_only, rejections);
        let plans = self.settle_wasm_plans(&mut analysis, env, count, &allowed);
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
        diagnostics_enabled: bool,
    ) -> Option<(
        Option<std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>>,
        WasmSettled,
    )> {
        // Under `--b-jit` no Cranelift code is generated, so no ISA is created.
        let base_only = crate::compiled::admission::stencil_only();
        let count = code.functions.len();
        let fixed_base = self.wasm_fixed_base(env, plans.guarded, plans.memory_slot);
        let isa = self.wasm_isa(root, root_only, diagnostics_enabled, base_only)?;
        let references = wasm_reference_sites(
            code,
            count,
            &plans.plans,
            &plans.full_plans,
            diagnostics_enabled,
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
        settled: &WasmSettled,
        isa: Option<&dyn cranelift_codegen::isa::TargetIsa>,
        (root, diagnostics_enabled): (Option<usize>, bool),
    ) -> Option<CodeLayout> {
        let base_only = crate::compiled::admission::stencil_only();
        let mut bodies =
            self.optimized_bodies(analysis, code, settled, isa, diagnostics_enabled)?;
        let mut stitched = baseline_stitches(analysis, code, settled, base_only);
        let mut layout = CodeLayout::new(settled.count);
        place_functions(
            &mut layout,
            settled.count,
            root,
            diagnostics_enabled,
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
        diagnostics_enabled: bool,
    ) -> Option<Vec<bool>> {
        let count = code.functions.len();
        let Some(root) = root else {
            return Some(vec![true; count]);
        };
        if root_only {
            return root_only_selection(code, root, count, diagnostics_enabled);
        }
        let mut selected = vec![false; count];
        let mut pending = vec![root];
        close_selection(code, root, &mut selected, &mut pending, diagnostics_enabled)?;
        self.close_profiled_targets(
            program,
            env,
            code,
            root,
            &mut selected,
            &mut pending,
            diagnostics_enabled,
        )?;
        if !within_function_limit(&selected, root, diagnostics_enabled) {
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
        selected: &mut Vec<bool>,
        pending: &mut Vec<usize>,
        diagnostics_enabled: bool,
    ) -> Option<()> {
        let Some(baseline) = self.programs.compiled(program).flatten() else {
            return Some(());
        };
        let count = code.functions.len();
        let profiled_targets = baseline.profiled_indirect_targets(self, program, env, &*selected);
        for target in profiled_targets {
            if target >= count || selected[target] {
                continue;
            }
            if diagnostics_enabled {
                eprintln!("QUENCH_WASM_JIT_PROFILED_INDIRECT_TARGET root={root} function={target}");
            }
            pending.push(target);
        }
        close_selection(code, root, selected, pending, diagnostics_enabled)
    }

    /// The greatest fixpoint of the callable set: every allowed function is assumed to compile, and
    /// those that cannot are dropped until nothing changes.
    fn settle_wasm_plans(
        &self,
        analysis: &mut Analysis<'_>,
        env: Value,
        count: usize,
        allowed: &[bool],
    ) -> WasmPlans {
        loop {
            // Each callable function's full plan, which its compilation reads, and the
            // interfaces its callers read.
            let (full_plans, memory_slot) =
                analysis
                    .settle_callable(&quench_runtime::bitset::BitSet::from_fn(count, |index| {
                        allowed[index]
                    }));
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
        diagnostics_enabled: bool,
        base_only: bool,
    ) -> Option<Option<std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>>> {
        if base_only {
            return Some(None);
        }
        let opt_level = jit_root_opt_level(root, root_only).ok()?;
        if diagnostics_enabled {
            eprintln!("QUENCH_WASM_JIT_OPT_LEVEL {opt_level}");
        }
        Some(Some(quench_runtime::vm::jit_backend::target_isa_at(
            opt_level,
        )?))
    }

    /// The optimizing bodies of the callable functions, built largest first so the longest compile
    /// starts at once; bodies come back by index. Without an ISA there are none.
    fn optimized_bodies(
        &self,
        analysis: &mut Analysis<'_>,
        code: &ResidualProgram,
        settled: &WasmSettled,
        isa: Option<&dyn cranelift_codegen::isa::TargetIsa>,
        diagnostics_enabled: bool,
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
        let build = build_order
            .into_iter()
            .map(|index| optimized_body(analysis, code, settled, isa, diagnostics_enabled, index));
        compile_built_functions(isa, settled.count, self.memory_policy(), build)
    }

    /// Installs the placed code as the program's compiled form: its memory, entries and, when they
    /// are recorded, its diagnostics.
    fn install_wasm_program(
        &self,
        program: ProgramId,
        compile_started: Option<std::time::Instant>,
        diagnostics_enabled: bool,
        layout: CodeLayout,
        settled: WasmSettled,
    ) -> Option<CompiledProgram> {
        let CodeLayout {
            bytes,
            offsets,
            spans,
            entries,
            ..
        } = layout;
        let WasmSettled {
            count,
            plans,
            memory_slot,
            guarded,
            fixed_base,
            references,
            entry_cells,
            ..
        } = settled;
        let ReferenceSites {
            call_sites,
            cache_sites,
            cache_count,
            ..
        } = references;
        let code_memory = CodeMemory::new(&bytes)?;
        let base = code_memory.pointer() as usize;
        write_perf_map("wasm-function", base, &bytes, &spans);
        publish_entries(&entry_cells, &entries, base);
        let table = body_table(&offsets, base);
        let mut positions = vec![NOT_COMPILED; count].into_boxed_slice();
        let functions = installed_functions(plans, entries, base, &mut positions);
        let diagnostics = diagnostics_enabled.then(|| {
            wasm_jit_diagnostics(
                self,
                program,
                count,
                functions.len(),
                bytes.len(),
                code_memory.length(),
                compile_started,
                call_sites,
            )
        });
        Some(CompiledProgram {
            _code: code_memory,
            table,
            _entry_cells: entry_cells,
            functions,
            positions,
            memory_slot,
            guarded,
            fixed_base,
            diagnostics,
            indirect_hits: indirect_profile::SiteHits::new(cache_count),
            reference_cache_sites: cache_sites,
        })
    }
}

/// The analysis of a compile of `program` over `env`, with a root experiment when a root is named.
fn wasm_analysis<'a>(
    vm: &'a Vm,
    program: ProgramId,
    code: &'a ResidualProgram,
    env: Value,
    root: Option<usize>,
    root_only: bool,
    compile_rejections: Option<&'a std::cell::RefCell<Vec<Option<String>>>>,
) -> Analysis<'a> {
    Analysis {
        experimental_root_compilation: root.is_some(),
        root_only,
        compile_rejections,
        ..Analysis::new(vm, program, code, env)
    }
}

/// Whether some function has a plan, and the root (when named) has one too.
fn wasm_plans_admitted(plans: &[Option<Plan>], root: Option<usize>) -> bool {
    !plans.iter().all(Option::is_none)
        && !root.is_some_and(|root| plans.get(root).is_none_or(Option::is_none))
}

/// Whether the selected functions are within the root's function limit; a rejection is reported when
/// diagnostics are recorded.
fn within_function_limit(selected: &[bool], root: usize, diagnostics_enabled: bool) -> bool {
    let selected_count = selected.iter().filter(|selected| **selected).count();
    if selected_count > MAX_JIT_ROOT_FUNCTIONS {
        if diagnostics_enabled {
            eprintln!(
                "QUENCH_WASM_JIT_ROOT_REJECTION root={root} functions={selected_count} limit={MAX_JIT_ROOT_FUNCTIONS}"
            );
        }
        return false;
    }
    true
}

/// Numbers the indirect reference sites of the callable functions, in function then instruction
/// order, with their diagnostics when they are recorded.
fn wasm_reference_sites(
    code: &ResidualProgram,
    count: usize,
    plans: &[Option<Plan>],
    full_plans: &[Option<Plan>],
    diagnostics_enabled: bool,
) -> Option<ReferenceSites> {
    let mut site_ids = vec![Vec::new(); count];
    let mut call_sites = Vec::new();
    let mut cache_sites = Vec::new();
    let mut cache_count = 0usize;
    // One pass over each callable function's full plan finds what every body's compilation
    // reads first: its indirect reference sites.
    for index in 0..count {
        if plans[index].is_none() {
            continue;
        }
        let full_plan = full_plans[index].as_ref()?;
        let function = &code.function(index);
        for (pc, packed) in function.code.iter().enumerate() {
            let instruction = function.widened(*packed);
            if Step::of(instruction.op(), instruction.imm())
                != Some(Step::Call(WasmCall::Reference))
            {
                continue;
            }
            let Slot::IndirectReference { table, .. } = full_plan.operand(pc) else {
                continue;
            };
            let site_id = cache_count;
            cache_count += 1;
            site_ids[index].push((pc, site_id));
            cache_sites.push((index, pc, table));
            if diagnostics_enabled {
                call_sites.push(reference_call_site(index, pc));
            }
        }
    }
    Some(ReferenceSites {
        site_ids,
        call_sites,
        cache_sites,
        cache_count,
    })
}

/// The diagnostics of one indirect reference site, with nothing counted yet.
fn reference_call_site(function: usize, pc: usize) -> ReferenceCallSiteDiagnostics {
    ReferenceCallSiteDiagnostics {
        function,
        pc,
        counts: std::cell::Cell::new(ReferenceCallSiteCounts::default()),
        targets: std::cell::RefCell::new(Vec::new()),
    }
}

/// One callable function's optimizing body, with its entry, when it is planned and builds.
fn optimized_body(
    analysis: &Analysis<'_>,
    code: &ResidualProgram,
    settled: &WasmSettled,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    diagnostics_enabled: bool,
    index: usize,
) -> Option<(usize, ir::Function, ir::Function)> {
    let full_plan = settled.full_plans[index].as_ref()?;
    let body_build_started = diagnostics_enabled.then(std::time::Instant::now);
    let body_memory_before = body_build_started.and_then(|_| jit_memory_snapshot());
    let admitted = admission::specialize(admission::UnitRequest {
        kind: admission::UnitKind::Wasm,
        facts: Default::default(),
    })
    .compiled()?;
    let built = WasmSpecializer {
        index,
        plans: &settled.plans,
        full_plan,
        reference_site_ids: &settled.references.site_ids[index],
        admitted,
        tier: WasmTierChoice::Optimizing {
            analysis,
            isa,
            guarded: settled.guarded,
            fixed_base: settled.fixed_base,
            diagnostics_enabled,
        },
    }
    .specialize(code);
    if let Some(started) = body_build_started {
        report_body_memory(index, started, body_memory_before);
    }
    let Ok(WasmResidual::Compiled(built, entry)) = built else {
        return None;
    };
    Some((index, built, entry))
}

/// Under `--b-jit`, each callable function's baseline stitched rows. A callee whose stitch fails
/// leaves the callable set, and the set is settled once it stops shrinking. Otherwise there are none.
fn baseline_stitches(
    analysis: &Analysis<'_>,
    code: &ResidualProgram,
    settled: &WasmSettled,
    base_only: bool,
) -> Vec<Option<Vec<u8>>> {
    if !base_only {
        return Vec::new();
    }
    let mut callable: Vec<bool> = settled.plans.iter().map(Option::is_some).collect();
    loop {
        let codes: Vec<Option<Vec<u8>>> = (0..settled.count)
            .map(|index| baseline_rows(analysis, code, settled, &callable, index))
            .collect();
        let kept: Vec<bool> = codes.iter().map(Option::is_some).collect();
        if kept == callable {
            break codes;
        }
        callable = kept;
    }
}

/// One callable function's baseline stitched rows, when it is still callable and stitches.
fn baseline_rows(
    analysis: &Analysis<'_>,
    code: &ResidualProgram,
    settled: &WasmSettled,
    callable: &[bool],
    index: usize,
) -> Option<Vec<u8>> {
    if !callable[index] {
        return None;
    }
    let full_plan = settled.full_plans[index].as_ref()?;
    let admitted = admission::specialize(admission::UnitRequest {
        kind: admission::UnitKind::Wasm,
        facts: Default::default(),
    })
    .compiled()?;
    let residual = WasmSpecializer {
        index,
        plans: &settled.plans,
        full_plan,
        reference_site_ids: &settled.references.site_ids[index],
        admitted,
        tier: WasmTierChoice::Baseline {
            analysis,
            memory_slot: settled.memory_slot,
            entry_cells: &settled.entry_cells,
            callable,
        },
    }
    .specialize(code);
    match residual.ok()? {
        WasmResidual::Rows(rows) => Some(rows),
        WasmResidual::Compiled(..) => None,
    }
}

/// Fills each entry cell with its entry's address, or zero when the function has no entry.
fn publish_entries(entry_cells: &[std::cell::Cell<usize>], entries: &[Option<usize>], base: usize) {
    for (cell, entry) in entry_cells.iter().zip(entries) {
        cell.set(entry.map_or(0, |entry| base + entry));
    }
}

/// The table of the functions' body addresses, zero where a function has no body.
fn body_table(offsets: &[Option<usize>], base: usize) -> Box<[usize]> {
    offsets
        .iter()
        .map(|offset| offset.map_or(0, |offset| base + offset))
        .collect()
}

/// The installed functions: the planned ones with an entry, numbered by position, with their
/// entry addresses at `base`.
fn installed_functions(
    plans: Vec<Option<Plan>>,
    entries: Vec<Option<usize>>,
    base: usize,
    positions: &mut [u32],
) -> Box<[CompiledFunction]> {
    plans
        .into_iter()
        .zip(entries)
        .enumerate()
        .filter_map(|(index, (plan, entry))| Some((index, plan?, entry?)))
        .enumerate()
        .map(|(position, (index, plan, entry))| {
            positions[index] = position as u32;
            // SAFETY: the entry was compiled with the `WasmEntry` signature in
            // the host's default calling convention.
            let entry = unsafe { std::mem::transmute::<usize, WasmEntry>(base + entry) };
            CompiledFunction {
                entry,
                params: plan.params,
                result: plan.result,
                native_entries: std::cell::Cell::new(0),
                direct_reference_entries: std::cell::Cell::new(0),
            }
        })
        .collect()
}
