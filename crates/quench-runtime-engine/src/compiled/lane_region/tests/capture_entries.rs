//! Lane region lowering tests: capture entries.

use super::*;

#[test]
fn inlined_capture_reads_require_an_admitted_invariant_callee() {
    let source = "let held=4,suspended=2;let prototype={};prototype.test=function(){return (this.state&held)!==0||this.state===suspended;};function other(){return this.state===held;}function run(task,count){const owner=task;let n=count|0,result=0;while(n>0){n=(n-1)|0;owner.state=(owner.state+1)|0;if(owner.test())result=(result+1)|0;}return result;}";
    let program = quench_runtime::Engine::specialize(source, "capture-entry.js").unwrap();
    let named = |name: &str| {
        program
            .functions
            .iter()
            .position(|body| {
                body.header()
                    .name
                    .is_some_and(|atom| &program.atoms[atom as usize] == name)
            })
            .unwrap()
    };
    let caller = named("run");
    let other = named("other") as u32;
    for polymorphic in [false, true] {
        let unit = lane_unit_for_program(&program, caller, other, polymorphic);
        assert_eq!(unit.frames.len(), if polymorphic { 2 } else { 1 });
        let header = loop_header_of(&unit);
        let captures = inlined_load_captures(&program, &unit, header);
        assert_eq!(
            captures.len(),
            if polymorphic { 0 } else { 2 },
            "{source}\n{}",
            program.disassemble()
        );
        if polymorphic {
            continue;
        }
        assert_entry_projection_admitted(&program, caller, &unit, header, captures.len());
    }
}

/// The lane unit for `caller` with its static call sites resolved to `other` when `polymorphic`.
fn lane_unit_for_program(
    program: &ResidualProgram,
    caller: usize,
    other: u32,
    polymorphic: bool,
) -> super::super::lane_unit::Unit {
    let targets = static_call_targets(&program);
    super::super::lane_unit::unit(
        &program,
        caller as u32,
        program.function(caller),
        &|function, pc| {
            let mut found: Vec<_> = targets[function as usize]
                .get(pc as usize)
                .into_iter()
                .flatten()
                .copied()
                .next()
                .map(|function| super::super::lane_unit::CallTarget {
                    function,
                    callee: CalleeBinding::Function,
                })
                .into_iter()
                .collect();
            if polymorphic && !found.is_empty() {
                found.push(super::super::lane_unit::CallTarget {
                    function: other,
                    callee: CalleeBinding::Function,
                });
            }
            found
        },
        &|id| program.function_get(id as usize),
    )
    .unwrap()
}

/// The first instruction that jumps back to itself or earlier: the loop header.
fn loop_header_of(unit: &super::super::lane_unit::Unit) -> usize {
    let header = unit
        .instructions
        .iter()
        .enumerate()
        .filter_map(|(pc, instruction)| {
            instruction
                .op()
                .control_flow_layout()
                .jumps()
                .then(|| instruction.jump_target() as usize)
                .filter(|target| *target <= pc)
        })
        .min()
        .unwrap();
    header
}

/// The inlined capture loads that the loop's invariant reads admit.
fn inlined_load_captures(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    header: usize,
) -> Vec<usize> {
    let loops = local_loops(
        &unit,
        &program.constants,
        header,
        &vec![None; unit.instructions.len()],
        &Default::default(),
    );
    let reads = invariant_reads(
        &program,
        &unit,
        &loops,
        &vec![None; unit.instructions.len()],
        &|_| false,
        &Default::default(),
    );
    let captures: Vec<_> = reads
        .values()
        .flatten()
        .map(|read| read.pc)
        .filter(|&pc| {
            unit.instructions[pc].op().is_load_capture()
                && matches!(
                    unit.origins[pc],
                    super::super::lane_unit::Origin::Inlined { .. }
                )
        })
        .collect();
    captures
}

#[test]
fn relation_capture_entry_preserves_noninteger_values_and_effects() {
    for (operator, strict) in [("==", false), ("===", true)] {
        for reversed in [false, true] {
            let comparison = if reversed {
                format!("limit{operator}this.bits")
            } else {
                format!("this.bits{operator}limit")
            };
            let source = relation_capture_source(&comparison, operator, strict);
            assert_relation_capture_throws(&source, operator, reversed);
        }
    }
}

#[test]
fn capture_entry_does_not_follow_a_copy_across_a_diamond() {
    let source = r#"
        let held=4;const prototype={};prototype.test=function(){return held|0;};
        function fieldChoice(a,b,flag,count){const first=a,second=b;let n=count|0,result=0;
            while(n>0){n=(n-1)|0;let selected=first;if(flag)selected=second;
                if(selected.test())result=(result+1)|0;}return result;}
        function calleeChoice(a,b,flag,count){const first=a,second=b;let n=count|0,result=0;
            while(n>0){n=(n-1)|0;let selected=first.test;if(flag)selected=second.test;
                if(selected())result=(result+1)|0;}return result;}
    "#;
    let program = quench_runtime::Engine::specialize(source, "capture-diamond.js").unwrap();
    let targets = static_call_targets(&program);
    for name in ["fieldChoice", "calleeChoice"] {
        let caller = program
            .functions
            .iter()
            .position(|body| {
                body.header()
                    .name
                    .is_some_and(|atom| &program.atoms[atom as usize] == name)
            })
            .unwrap();
        let unit = unit_of_diamond_caller(&program, &targets, caller);
        assert_skipped_copy_proves_nothing(&program, &unit, name);
    }
}

/// The lane unit of a diamond caller, with its static call sites resolved from `targets`.
fn unit_of_diamond_caller(
    program: &ResidualProgram,
    targets: &[Vec<super::super::lane_unit::static_hints::StaticTargets>],
    caller: usize,
) -> super::super::lane_unit::Unit {
    super::super::lane_unit::unit(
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
                .map(|function| super::super::lane_unit::CallTarget {
                    function,
                    callee: CalleeBinding::Function,
                })
                .into_iter()
                .collect()
        },
        &|id| program.function_get(id as usize),
    )
    .unwrap()
}

/// A copy that the diamond skips proves no inlined capture for `name`'s loop.
fn assert_skipped_copy_proves_nothing(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    name: &str,
) {
    assert_eq!(
        unit.frames.len(),
        1,
        "exercise an actual inline marker: {name}"
    );
    let loops = local_loops(
        &unit,
        &program.constants,
        0,
        &vec![None; unit.instructions.len()],
        &Default::default(),
    );
    assert!(!loops.is_empty(), "exercise an eligible loop: {name}");
    let reads = invariant_reads(
        &program,
        &unit,
        &loops,
        &vec![None; unit.instructions.len()],
        &|_| false,
        &Default::default(),
    );
    assert!(
        !reads
            .values()
            .flatten()
            .any(|read| unit.instructions[read.pc].op().is_load_capture()
                && matches!(
                    unit.origins[read.pc],
                    super::super::lane_unit::Origin::Inlined { .. }
                )),
        "a skipped copy cannot prove the closure environment: {name}\n{}",
        program.disassemble()
    );
}

#[test]
fn capture_entry_preserves_distinct_environments_and_mutations() {
    let source = capture_entry_source();
    for typescript in [false, true] {
        let program = if typescript {
            quench_runtime::Engine::specialize_typescript(&source, "capture-entry.cts")
        } else {
            quench_runtime::Engine::specialize(&source, "capture-entry.cjs")
        }
        .unwrap();
        compile_linked_unit(&program);
        for mode in [
            quench_runtime::ExecutionMode::Interpreted,
            quench_runtime::ExecutionMode::Compiled,
        ] {
            let mut vm =
                quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
            vm.set_execution_mode(mode);
            #[cfg(not(quench_profiled))]
            vm.programs.enable_js_jit_diagnostics();
            vm.programs.enable_js_lane_methods();
            let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
            assert_eq!(
                error.thrown_value(),
                Some(Value::integer(42)),
                "{mode:?}: {error}"
            );
        }
    }
}

/// Compiles every native function of the linked unit, so the inliner runs as it does in the image.
fn compile_linked_unit(program: &ResidualProgram) {
    // Exercise the linked unit/inliner path too: execution through
    // the dynamic VM alone need not select the same region entries.
    let module = crate::native_object::lower_native_js_module(&program, "capture_entry").unwrap();
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for function in module.functions {
        if let crate::native_object::NativeFunction::Definition { function, .. } = function {
            quench_runtime::vm::jit_backend::compile_function(function, &*isa, None, |_, _| Ok(()))
                .unwrap();
        }
    }
}
