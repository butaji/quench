//! Lane unit tests: terminal calls.

use super::*;

#[test]
fn terminal_leaf_uses_the_existing_caller_return_and_strict_calls_residualize() {
    for strict in [false, true] {
        let directive = if strict { "'use strict';" } else { "" };
        let source = format!(
            "let p={{}};p.leaf=function(x){{this.count=this.count+1;return x+this.count;}};function run(o,x){{{directive}return o.leaf(x);}}"
        );
        let program = quench_runtime::Engine::specialize(&source, "terminal-inline.js").unwrap();
        let caller = program
            .functions
            .iter()
            .position(|body| {
                body.header()
                    .name
                    .is_some_and(|name| &program.atoms[name as usize] == "run")
            })
            .unwrap();
        let targets = static_call_targets(&program);
        let original_terminal = program.function(caller).code.len() - 1;
        let unit = unit(
            &program,
            caller as u32,
            program.function(caller),
            &|function, pc| {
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
            },
            &|id| program.function_get(id as usize),
        )
        .unwrap();
        if strict {
            assert!(
                unit.frames.is_empty(),
                "strict terminal calls preserve VM tail-call policy"
            );
            continue;
        }
        assert_eq!(unit.frames.len(), 1);
        assert!(
            !unit
                .instructions
                .iter()
                .any(|instruction| instruction.op().class().eq(&Class::Call))
        );
        let terminal = unit.instructions.len() - 1;
        let returned = unit.instructions[terminal];
        assert_eq!(returned.op(), Op::Return);
        assert_eq!(
            unit.origins[terminal],
            Origin::Caller(original_terminal as u32),
            "completion must recover at the original Return, never the Call"
        );
        assert!(
            unit.instructions
                .iter()
                .any(|instruction| instruction.op().class().eq(&Class::Move)
                    && instruction.result_register() == returned.register_a())
        );
        assert!(
            unit.instructions
                .iter()
                .any(|instruction| instruction.op().class().eq(&Class::Jump)
                    && instruction.jump_target() as usize == terminal)
        );
        let live = unit
            .register_masks(&program, caller as u32)
            .expect("terminal splice liveness");
        assert!(live.is_live(terminal, returned.register_a()));
    }
}

#[test]
fn nested_strict_terminal_calls_residualize_in_their_own_caller() {
    for strict in [false, true] {
        let directive = if strict { "'use strict';" } else { "" };
        let source = format!(
            "let p={{}};p.leaf=function(x){{return x+1;}};p.middle=function(o,x){{{directive}return o.leaf(x);}};function run(o,x){{let r=o.middle(o,x);return r+1;}}"
        );
        let program =
            quench_runtime::Engine::specialize(&source, "nested-terminal-inline.js").unwrap();
        let caller = program
            .functions
            .iter()
            .position(|body| {
                body.header()
                    .name
                    .is_some_and(|name| &program.atoms[name as usize] == "run")
            })
            .unwrap();
        let targets = static_call_targets(&program);
        let unit = unit(
            &program,
            caller as u32,
            program.function(caller),
            &|function, pc| {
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
            },
            &|id| program.function_get(id as usize),
        )
        .unwrap();
        if strict {
            assert!(
                unit.frames.is_empty(),
                "a nested strict terminal call must keep its VM tail-call policy"
            );
        } else {
            assert_eq!(
                unit.frames.len(),
                2,
                "ordinary nested terminal calls retain recursive expansion"
            );
            assert_eq!(unit.frames[0].parent, None);
            assert_eq!(unit.frames[1].parent, Some(0));
            assert!(
                !unit
                    .instructions
                    .iter()
                    .any(|instruction| instruction.op().class().eq(&Class::Call))
            );
        }
    }
}
