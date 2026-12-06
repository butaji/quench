//! The diagnostics of a compiled Wasm program: its counters, import names and per-body build reports.

use super::*;

/// The diagnostics of one compiled program, when they are recorded.
pub(super) fn wasm_jit_diagnostics(
    vm: &Vm,
    program: ProgramId,
    count: usize,
    compiled_functions: usize,
    code_bytes: usize,
    mapped_bytes: usize,
    compile_started: Option<std::time::Instant>,
    reference_call_sites: Vec<ReferenceCallSiteDiagnostics>,
) -> WasmJitDiagnostics {
    let import_callout_names = wasm_import_callout_names(vm, program);
    let import_callout_counts = import_callout_names
        .iter()
        .map(|_| std::cell::Cell::new(0))
        .collect();
    WasmJitDiagnostics {
        program: program.raw(),
        total_functions: count,
        compiled_functions,
        code_bytes,
        mapped_bytes,
        compile_ns: compile_started.map_or(0, |started| started.elapsed().as_nanos()),
        native_entry_requests: zero_counters(count),
        native_entry_samples: zero_counters(count),
        native_entry_sampled_ns: zero_counters(count),
        interpreter_fallback_entries: zero_counters(count),
        compiled_to_vm_callouts: std::cell::Cell::new(0),
        compiled_import_callouts: std::cell::Cell::new(0),
        compiled_known_callouts: std::cell::Cell::new(0),
        compiled_reference_callouts: std::cell::Cell::new(0),
        emscripten_memcpy_fast_path_hits: std::cell::Cell::new(0),
        import_callout_names,
        import_callout_counts,
        reference_call_sites,
    }
}

/// The program's imports, numbered as its Wasm functions, with their module and name.
fn wasm_import_callout_names(vm: &Vm, program: ProgramId) -> Vec<(u32, u32, String, String)> {
    vm.program_state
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
        .unwrap_or_default()
}

/// The counters of a program's functions, all zero.
fn zero_counters(count: usize) -> Vec<std::cell::Cell<u64>> {
    (0..count).map(|_| std::cell::Cell::new(0)).collect()
}

/// Reports one body's build time and memory, from its start and the memory before it was built.
pub(super) fn report_body_memory(
    index: usize,
    started: std::time::Instant,
    body_memory_before: Option<(u64, u64)>,
) {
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
