//! Compiling a Wasm program: roots, plans, builds and the installed code.

use super::*;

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
        let count = code.functions.len();
        let allowed = if let Some(root) = root.filter(|_| root_only) {
            let mut selected = vec![false; count];
            let Some(function) = code.function_get(root) else {
                if diagnostics_enabled {
                    eprintln!("QUENCH_WASM_JIT_ROOT_REJECTION root={root} invalid-function={root}");
                }
                return None;
            };
            if function.code.len() > MAX_JIT_ROOT_BYTECODES_PER_FUNCTION {
                if diagnostics_enabled {
                    eprintln!(
                        "QUENCH_WASM_JIT_ROOT_REJECTION root={root} function={root} bytecodes={} limit={MAX_JIT_ROOT_BYTECODES_PER_FUNCTION}",
                        function.code.len()
                    );
                }
                return None;
            }
            selected[root] = true;
            selected
        } else if let Some(root) = root {
            let mut selected = vec![false; count];
            let mut pending = vec![root];
            while let Some(index) = pending.pop() {
                let Some(selected_function) = selected.get_mut(index) else {
                    if diagnostics_enabled {
                        eprintln!(
                            "QUENCH_WASM_JIT_ROOT_REJECTION root={root} invalid-function={index}"
                        );
                    }
                    return None;
                };
                if *selected_function {
                    continue;
                }
                let function = code.function_get(index)?;
                if function.code.len() > MAX_JIT_ROOT_BYTECODES_PER_FUNCTION {
                    if diagnostics_enabled {
                        eprintln!(
                            "QUENCH_WASM_JIT_ROOT_REJECTION root={root} function={index} bytecodes={} limit={MAX_JIT_ROOT_BYTECODES_PER_FUNCTION}",
                            function.code.len()
                        );
                    }
                    return None;
                }
                *selected_function = true;
                for packed in &function.code {
                    let instruction = function.widened(*packed);
                    if let Some(callee) = Step::of(instruction.op(), instruction.imm())
                        .and_then(|step| step.callee(instruction))
                    {
                        pending.push(callee);
                    }
                }
            }
            // A selective tier normally follows only statically known calls.
            // Before this promotion, however, the eager artifact has already
            // observed hot `call_indirect` targets. Add a bounded set of those
            // callees from call sites inside this root's static closure; the
            // generated call still keeps the dynamic resolver as its miss
            // path.
            if let Some(baseline) = self.programs.compiled(program).flatten() {
                let profiled_targets =
                    baseline.profiled_indirect_targets(self, program, env, &selected);
                for target in profiled_targets {
                    if target >= count || selected[target] {
                        continue;
                    }
                    if diagnostics_enabled {
                        eprintln!(
                            "QUENCH_WASM_JIT_PROFILED_INDIRECT_TARGET root={root} function={target}"
                        );
                    }
                    pending.push(target);
                }
                while let Some(index) = pending.pop() {
                    let Some(selected_function) = selected.get_mut(index) else {
                        if diagnostics_enabled {
                            eprintln!(
                                "QUENCH_WASM_JIT_ROOT_REJECTION root={root} invalid-function={index}"
                            );
                        }
                        return None;
                    };
                    if *selected_function {
                        continue;
                    }
                    let function = code.function_get(index)?;
                    if function.code.len() > MAX_JIT_ROOT_BYTECODES_PER_FUNCTION {
                        if diagnostics_enabled {
                            eprintln!(
                                "QUENCH_WASM_JIT_ROOT_REJECTION root={root} function={index} bytecodes={} limit={MAX_JIT_ROOT_BYTECODES_PER_FUNCTION}",
                                function.code.len()
                            );
                        }
                        return None;
                    }
                    *selected_function = true;
                    for packed in &function.code {
                        let instruction =
                            function.widened(*packed);
                        if let Some(callee) = Step::of(instruction.op(), instruction.imm())
                            .and_then(|step| step.callee(instruction))
                        {
                            pending.push(callee);
                        }
                    }
                }
            }
            let selected_count = selected.iter().filter(|selected| **selected).count();
            if selected_count > MAX_JIT_ROOT_FUNCTIONS {
                if diagnostics_enabled {
                    eprintln!(
                        "QUENCH_WASM_JIT_ROOT_REJECTION root={root} functions={selected_count} limit={MAX_JIT_ROOT_FUNCTIONS}"
                    );
                }
                return None;
            }
            selected
        } else {
            vec![true; count]
        };
        let mut analysis = Analysis {
            experimental_root_compilation: root.is_some(),
            root_only,
            compile_rejections: compile_rejections.as_ref(),
            ..Analysis::new(self, program, &code, env)
        };
        // The callable set is the greatest fixpoint: assume every function
        // compiles, drop those that cannot, until nothing changes.
        // Each callable function's full plan, which its compilation reads, and the
        // interfaces its callers read.
        let mut full_plans: Vec<Option<Plan>>;
        let mut plans: Vec<Option<Plan>>;
        let mut memory_slot;
        let mut guarded;
        loop {
            (full_plans, memory_slot) = analysis.settle_callable(&quench_runtime::bitset::BitSet::from_fn(count, |index| allowed[index]));
            plans = full_plans.iter().map(|plan| plan.as_ref().map(Plan::interface)).collect();
            // Accesses may rely on the guard when the memory has one and
            // this host resumes guard faults.
            let stable_memory = memory_slot.is_some_and(|slot| {
                self.heap_reads()
                    .environment_slot(env, slot as usize)
                    .and_then(|binding| guarded_memory(self, binding))
                    .is_some()
            });
            guarded = guard_trampoline().is_some() && stable_memory;
            // Callouts need a stable base, not fault-based bounds checks.
            // Hosts without a fault trampoline retain explicit bounds checks.
            if !analysis.callouts || stable_memory || memory_slot.is_none() {
                break;
            }
            analysis.callouts = false;
        }
        let memory_shared = memory_slot.is_some_and(|slot| {
            self.heap_reads()
                .environment_slot(env, slot as usize)
                .and_then(|binding| self.heap_reads().get(binding))
                .is_some_and(|cell| matches!(cell, Cell::WasmMemory { bytes, .. } if matches!(**bytes, quench_runtime::wasm::memory::MemoryStorage::Shared(_))))
        });
        analysis.grows_memory = wasm_growth::growing_functions(&code, count, memory_shared);
        if plans.iter().all(Option::is_none) {
            return None;
        }
        if root.is_some_and(|root| plans.get(root).is_none_or(Option::is_none)) {
            return None;
        }
        let fixed_base = guarded
            .then(|| {
                let binding = self.heap_reads().environment_slot(env, memory_slot? as usize)?;
                displacement_base(guarded_memory(self, binding)?.0)
            })
            .flatten();
        // Under `--b-jit` no Cranelift code is generated, so no ISA is created.
        let base_only = crate::compiled::admission::stencil_only();
        let isa = if base_only {
            None
        } else {
            let opt_level = jit_root_opt_level(root, root_only).ok()?;
            if diagnostics_enabled {
                eprintln!("QUENCH_WASM_JIT_OPT_LEVEL {opt_level}");
            }
            Some(quench_runtime::vm::jit_backend::target_isa_at(opt_level)?)
        };
        let mut reference_site_ids = vec![Vec::new(); count];
        let mut reference_call_sites = Vec::new();
        let mut reference_cache_sites = Vec::new();
        let mut reference_cache_count = 0usize;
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
                if Step::of(instruction.op(), instruction.imm()) != Some(Step::Call(WasmCall::Reference)) {
                    continue;
                }
                let Slot::IndirectReference { table, .. } = full_plan.operand(pc) else {
                    continue;
                };
                let site_id = reference_cache_count;
                reference_cache_count += 1;
                reference_site_ids[index].push((pc, site_id));
                reference_cache_sites.push((index, pc, table));
                if diagnostics_enabled {
                    reference_call_sites.push(ReferenceCallSiteDiagnostics {
                        function: index,
                        pc,
                        counts: std::cell::Cell::new(ReferenceCallSiteCounts::default()),
                        targets: std::cell::RefCell::new(Vec::new()),
                    });
                }
            }
        }
        let mut bytes = Vec::new();
        let mut offsets = vec![None; count];
        let mut spans = Vec::new();
        let mut entries = vec![None; count];
        // Stitched rows call a function through its cell, filled once the code is placed.
        let entry_cells: Box<[std::cell::Cell<usize>]> = (0..count).map(|_| std::cell::Cell::new(0)).collect();
        let mut calls = Vec::new();
        let place = |bytes: &mut Vec<u8>, code: Vec<u8>| {
            bytes.resize(bytes.len().next_multiple_of(FUNCTION_ALIGNMENT), 0);
            let offset = bytes.len();
            bytes.extend_from_slice(&code);
            offset
        };
        let projected_code_len = |current: usize, appended: usize| {
            current
                .checked_add(FUNCTION_ALIGNMENT - 1)
                .map(|aligned| aligned / FUNCTION_ALIGNMENT * FUNCTION_ALIGNMENT)?
                .checked_add(appended)
        };
        // Largest first: the longest compile starts at once and the rest fill around it, so
        // the slowest function does not finish last on one worker (bodies are placed by index).
        // Without an ISA (`--b-jit`) no body or Cranelift entry exists: `bodies` stays empty.
        let mut bodies = Vec::new();
        if let Some(isa) = isa.as_deref() {
            analysis.unrolls = program_unrolls(&code);
            let mut build_order: Vec<usize> = (0..count).filter(|&index| plans[index].is_some()).collect();
            build_order.sort_by_key(|&index| std::cmp::Reverse(code.function(index).code.len()));
            let build = build_order.into_iter().map(|index| {
                let full_plan = full_plans[index].as_ref()?;
                let body_build_started = diagnostics_enabled.then(std::time::Instant::now);
                let body_memory_before = body_build_started.and_then(|_| jit_memory_snapshot());
                let admitted = admission::specialize(admission::UnitRequest { kind: admission::UnitKind::Wasm, facts: Default::default() }).compiled()?;
                let built = WasmSpecializer {
                    index,
                    plans: &plans,
                    full_plan,
                    reference_site_ids: &reference_site_ids[index],
                    admitted,
                    tier: WasmTierChoice::Optimizing { analysis: &analysis, isa, guarded, fixed_base, diagnostics_enabled },
                }
                .specialize(&code);
                if let Some(started) = body_build_started {
                    let memory_after = jit_memory_snapshot();
                    eprintln!(
                        "QUENCH_WASM_JIT_BODY_MEMORY function={index} elapsed_us={} rss_kib_before={:?} rss_kib_after={:?} hwm_kib_before={:?} hwm_kib_after={:?}",
                        started.elapsed().as_micros(),
                        body_memory_before.map(|memory| memory.0),
                        memory_after.map(|memory| memory.0),
                        body_memory_before.map(|memory| memory.1),
                        memory_after.map(|memory| memory.1),
                    );
                }
                let Ok(WasmResidual::Compiled(built, entry)) = built else { return None };
                Some((index, built, entry))
            });
            bodies = compile_built_functions(isa, count, self.memory_policy(), build)?;
        }
        // Under `--b-jit` each function's entry is its stitched rows. A callee whose stitch fails
        // has no entry cell, so it leaves `callable` and its callers call it through the VM
        // (`CALL_VM`) instead of failing. Only a movable memory (`memory_stable` false) refuses
        // that call, so there a caller still fails with its callee; the set only shrinks.
        let mut stitched: Vec<Option<Vec<u8>>> = if base_only {
            let mut callable: Vec<bool> = plans.iter().map(Option::is_some).collect();
            loop {
                let codes: Vec<Option<Vec<u8>>> = (0..count)
                    .map(|index| {
                        if !callable[index] {
                            return None;
                        }
                        let full_plan = full_plans[index].as_ref()?;
                        let admitted = admission::specialize(admission::UnitRequest { kind: admission::UnitKind::Wasm, facts: Default::default() }).compiled()?;
                        let residual = WasmSpecializer {
                            index,
                            plans: &plans,
                            full_plan,
                            reference_site_ids: &reference_site_ids[index],
                            admitted,
                            tier: WasmTierChoice::Baseline {
                                analysis: &analysis,
                                memory_slot,
                                entry_cells: &entry_cells,
                                callable: &callable,
                            },
                        }
                        .specialize(&code);
                        match residual.ok()? {
                            WasmResidual::Rows(rows) => Some(rows),
                            WasmResidual::Compiled(..) => None,
                        }
                    })
                    .collect();
                let kept: Vec<bool> = codes.iter().map(Option::is_some).collect();
                if kept == callable {
                    break codes;
                }
                callable = kept;
            }
        } else {
            Vec::new()
        };
        for index in 0..count {
            if plans[index].is_none() {
                continue;
            }
            if base_only {
                // `--b-jit`: the stitched rows are the entry, and the table names them as the
                // body too (the same `WasmEntry` ABI, so indirect calls enter them directly).
                // A function whose stitch failed has no native entry: it runs in the interpreter.
                let Some(stitched) = stitched[index].take() else {
                    continue;
                };
                let stitched_projected_len = projected_code_len(bytes.len(), stitched.len())?;
                if let Some(root) = root
                    && stitched_projected_len > MAX_JIT_ROOT_CODE_BYTES
                {
                    if diagnostics_enabled {
                        eprintln!(
                            "QUENCH_WASM_JIT_ROOT_REJECTION root={root} native-code-bytes={stitched_projected_len} limit={MAX_JIT_ROOT_CODE_BYTES}",
                        );
                    }
                    return None;
                }
                let stitched_len = stitched.len();
                let offset = place(&mut bytes, stitched);
                offsets[index] = Some(offset);
                spans.push((offset, stitched_len, index));
                entries[index] = Some(offset);
                continue;
            }
            let (body, function_calls, entry) = bodies[index].take()?;
            let body_projected_len = projected_code_len(bytes.len(), body.len())?;
            if let Some(root) = root
                && body_projected_len > MAX_JIT_ROOT_CODE_BYTES
            {
                if diagnostics_enabled {
                    eprintln!(
                        "QUENCH_WASM_JIT_ROOT_REJECTION root={root} native-code-bytes={body_projected_len} limit={MAX_JIT_ROOT_CODE_BYTES}",
                    );
                }
                return None;
            }
            let body_len = body.len();
            let offset = place(&mut bytes, body);
            offsets[index] = Some(offset);
            spans.push((offset, body_len, index));
            calls.extend(function_calls.into_iter().map(|call| (offset, call)));
            let entry_projected_len = projected_code_len(bytes.len(), entry.len())?;
            if let Some(root) = root
                && entry_projected_len > MAX_JIT_ROOT_CODE_BYTES
            {
                if diagnostics_enabled {
                    eprintln!(
                        "QUENCH_WASM_JIT_ROOT_REJECTION root={root} native-code-bytes={entry_projected_len} limit={MAX_JIT_ROOT_CODE_BYTES}",
                    );
                }
                return None;
            }
            entries[index] = Some(place(&mut bytes, entry));
        }
        for (offset, call) in calls {
            link(&mut bytes, offset, &call, offsets[call.callee]?)?;
        }
        let memory = CodeMemory::new(&bytes)?;
        let mapped_bytes = memory.length();
        let base = memory.pointer() as usize;
        write_perf_map("wasm-function", base, &bytes, &spans);
        for (cell, entry) in entry_cells.iter().zip(&entries) {
            cell.set(entry.map_or(0, |entry| base + entry));
        }
        let table: Box<[usize]> = offsets
            .iter()
            .map(|offset| offset.map_or(0, |offset| base + offset))
            .collect();
        let mut positions = vec![NOT_COMPILED; count].into_boxed_slice();
        let functions: Box<[CompiledFunction]> = plans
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
            .collect();
        let compiled_functions = functions.len();
        let diagnostics = diagnostics_enabled.then(|| {
            let import_callout_names = self
                .programs
                .wasm_signatures(program)
                .map(|signatures| {
                    signatures
                        .imports()
                        .iter()
                        .enumerate()
                        .map(|(function, import)| {
                            (
                                u32::try_from(function).expect("Wasm function indices fit in u32"),
                                import.name.index,
                                import.name.module.clone(),
                                import.name.name.clone(),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let import_callout_counts = import_callout_names
                .iter()
                .map(|_| std::cell::Cell::new(0))
                .collect();
            WasmJitDiagnostics {
                program: program.raw(),
                total_functions: count,
                compiled_functions,
                code_bytes: bytes.len(),
                mapped_bytes,
                compile_ns: compile_started.map_or(0, |started| started.elapsed().as_nanos()),
                native_entry_requests: (0..count).map(|_| std::cell::Cell::new(0)).collect(),
                native_entry_samples: (0..count).map(|_| std::cell::Cell::new(0)).collect(),
                native_entry_sampled_ns: (0..count).map(|_| std::cell::Cell::new(0)).collect(),
                interpreter_fallback_entries: (0..count).map(|_| std::cell::Cell::new(0)).collect(),
                compiled_to_vm_callouts: std::cell::Cell::new(0),
                compiled_import_callouts: std::cell::Cell::new(0),
                compiled_known_callouts: std::cell::Cell::new(0),
                compiled_reference_callouts: std::cell::Cell::new(0),
                emscripten_memcpy_fast_path_hits: std::cell::Cell::new(0),
                import_callout_names,
                import_callout_counts,
                reference_call_sites,
            }
        });
        Some(CompiledProgram {
            _code: memory,
            table,
            _entry_cells: entry_cells,
            functions,
            positions,
            memory_slot,
            guarded,
            fixed_base,
            diagnostics,
            indirect_hits: indirect_profile::SiteHits::new(reference_cache_count),
            reference_cache_sites,
        })
    }
}
