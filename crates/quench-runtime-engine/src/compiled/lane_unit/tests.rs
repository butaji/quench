use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{Class, Op};
#[path = "tests/hints.rs"]
mod hints;
#[path = "tests/liveness_and_bindings.rs"]
mod liveness_and_bindings;
#[path = "tests/terminal_calls.rs"]
mod terminal_calls;

fn check_method_hint(definition: &str, expected: usize) {
    let source = format!(
        "{definition} function caller(receiver){{let result=receiver.probe();return result;}}"
    );
    for typescript in [false, true] {
        let admitted = if typescript {
            quench_runtime::Engine::specialize_typescript(&source, "method-hints.cts")
        } else {
            quench_runtime::Engine::specialize(&source, "method-hints.cjs")
        };
        let program = match admitted {
            Ok(program) => program,
            Err(errors) if typescript && expected != 1 => {
                // OXC rejects duplicate TypeScript implementations;
                // JavaScript's accepted duplicate still exercises the
                // conflicting-definition path below.
                assert!(
                    errors.iter().any(|error| error
                        .syntax_message()
                        .contains("Identifier `probe` has already been declared")),
                    "{definition}: {errors:?}"
                );
                continue;
            }
            Err(errors) => panic!("{definition}: {errors:?}"),
        };
        let caller = caller_index(&program);
        let targets = static_call_targets(&program);
        assert_eq!(
            targets[caller].iter().map(|site| site.len()).sum::<usize>(),
            expected,
            "{definition}\n{}",
            program.disassemble()
        );
        if expected == 1 {
            assert_hint_reaches_inliner(&program, caller, &targets, definition);
        }
    }
}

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
            .any(|instruction| instruction.op().class().eq(&Class::Return)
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
