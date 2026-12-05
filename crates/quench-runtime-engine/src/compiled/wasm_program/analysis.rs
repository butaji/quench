use super::*;

/// The analysis of a compile of `program` over `env`, with a root experiment when a root is named.
pub(super) fn wasm_analysis<'a>(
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
pub(super) fn wasm_plans_admitted(plans: &[Option<Plan>], root: Option<usize>) -> bool {
    !plans.iter().all(Option::is_none)
        && !root.is_some_and(|root| plans.get(root).is_none_or(Option::is_none))
}

/// Whether the selected functions are within the root's function limit; a rejection is reported when
/// diagnostics are recorded.
pub(super) fn within_function_limit(
    selected: &[bool],
    root: usize,
    diagnostics_enabled: bool,
) -> bool {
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
pub(super) fn wasm_reference_sites(
    code: &ResidualProgram,
    count: usize,
    plans: &[Option<Plan>],
    full_plans: &[Option<Plan>],
    diagnostics_enabled: bool,
) -> Option<ReferenceSites> {
    let mut sites = ReferenceSites {
        site_ids: vec![Vec::new(); count],
        call_sites: Vec::new(),
        cache_sites: Vec::new(),
        cache_count: 0,
    };
    // One pass over each callable function's full plan finds what every body's compilation
    // reads first: its indirect reference sites.
    for index in 0..count {
        if plans[index].is_none() {
            continue;
        }
        let full_plan = full_plans[index].as_ref()?;
        number_reference_sites(code, index, full_plan, diagnostics_enabled, &mut sites);
    }
    Some(sites)
}

/// Numbers the indirect reference sites of function `index`, in instruction order, from its full
/// plan: each takes the next cache site ID.
fn number_reference_sites(
    code: &ResidualProgram,
    index: usize,
    full_plan: &Plan,
    diagnostics_enabled: bool,
    sites: &mut ReferenceSites,
) {
    let function = &code.function(index);
    for (pc, packed) in function.code.iter().enumerate() {
        let instruction = function.widened(*packed);
        if Step::of(instruction.op(), instruction.imm()) != Some(Step::Call(WasmCall::Reference)) {
            continue;
        }
        let Slot::IndirectReference { table, .. } = full_plan.operand(pc) else {
            continue;
        };
        let site_id = sites.cache_count;
        sites.cache_count += 1;
        sites.site_ids[index].push((pc, site_id));
        sites.cache_sites.push((index, pc, table));
        if diagnostics_enabled {
            sites.call_sites.push(reference_call_site(index, pc));
        }
    }
}

/// The diagnostics of one indirect reference site, with nothing counted yet.
pub(super) fn reference_call_site(function: usize, pc: usize) -> ReferenceCallSiteDiagnostics {
    ReferenceCallSiteDiagnostics {
        function,
        pc,
        counts: std::cell::Cell::new(ReferenceCallSiteCounts::default()),
        targets: std::cell::RefCell::new(Vec::new()),
    }
}
