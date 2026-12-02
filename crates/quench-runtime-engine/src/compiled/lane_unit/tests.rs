use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::Class;
#[path = "tests/liveness_and_bindings.rs"]
mod liveness_and_bindings;


/// The index of the function named `caller` in the program.
fn caller_index(program: &quench_runtime::ResidualProgram) -> usize {
    program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "caller")
        })
        .unwrap()
}

/// The call targets the static hints name at `pc` of `function`, as the inliner's planner reads them.
fn hint_call_targets(
    targets: &[Vec<super::static_hints::StaticTargets>],
    function: u32,
    pc: u32,
) -> Vec<CallTarget> {
    targets[function as usize]
        .get(pc as usize)
        .into_iter()
        .flatten()
        .copied()
        .next()
        .map(|function| CallTarget {
            function,
            callee: CalleeBinding::Function,
        })
        .into_iter()
        .collect()
}

/// Checks that the method hint's single target reaches the shared guarded inliner as one frame.
fn assert_hint_reaches_inliner(
    program: &quench_runtime::ResidualProgram,
    caller: usize,
    targets: &[Vec<super::static_hints::StaticTargets>],
    definition: &str,
) {
    let target = targets[caller].iter().flatten().copied().next().unwrap();
    assert!(
        program
            .function(target as usize)
            .instructions()
            .any(|instruction| instruction.op().class() == Class::Return
                || instruction.returns_from_frame())
    );
    let unit = unit(
        program,
        caller as u32,
        program.function(caller),
        &|function, pc| hint_call_targets(targets, function, pc),
        &|id| program.function_get(id as usize),
    )
    .unwrap();
    assert_eq!(
        unit.frames.len(),
        1,
        "method hint must reach the shared guarded inliner: {definition}"
    );
    assert_eq!(
        unit.frames[0].target,
        CallTarget {
            function: target,
            callee: CalleeBinding::Function
        }
    );
}

fn named(program: &quench_runtime::ResidualProgram, name: &str) -> u32 {
    program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap() as u32
}
