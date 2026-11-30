//! Selecting the functions a Wasm program's root compile takes: the root alone, or its static
//! call closure.

use super::*;

/// The functions of a root-only compile: the root alone, when its code is within the root limit.
pub(super) fn root_only_selection(code: &ResidualProgram, root: usize, count: usize, diagnostics_enabled: bool) -> Option<Vec<bool>> {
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
    Some(selected)
}

/// Selects every function reachable from `pending` through static calls, within the root limit.
pub(super) fn close_selection(
    code: &ResidualProgram,
    root: usize,
    selected: &mut [bool],
    pending: &mut Vec<usize>,
    diagnostics_enabled: bool,
) -> Option<()> {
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
        push_callees(function, pending);
    }
    Some(())
}

/// Pushes the callees the instructions of `function` name onto `pending`.
fn push_callees(function: &Function, pending: &mut Vec<usize>) {
    for packed in &function.code {
        let instruction = function.widened(*packed);
        if let Some(callee) = Step::of(instruction.op(), instruction.imm())
            .and_then(|step| step.callee(instruction))
        {
            pending.push(callee);
        }
    }
}
